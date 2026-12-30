// SPDX-License-Identifier: GPL-3.0-or-later
//! Network connections (SMB, SFTP, FTP and WebDAV) through GIO/GVfs.
//!
//! Only connection metadata (protocol, server, optional path, username and
//! SMB domain) is stored in `~/.config/parvaz/connections.conf`. Passwords are
//! never written to disk: GVfs asks for them through GtkMountOperation and can
//! keep them in the desktop keyring.

use crate::app::AppState;
use crate::devices::{self, Device, DeviceClass};
use crate::i18n;
use crate::model::Location;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

pub const SCHEMES: &[&str] = &["smb", "sftp", "ftp", "dav", "davs"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkConnection {
    pub scheme: String,
    pub server: String,
    /// 0 means the protocol's default port.
    pub port: u16,
    /// Share (SMB) or path, without leading/trailing slashes.
    pub path: String,
    pub username: String,
    /// SMB workgroup / domain (ignored for other protocols).
    pub domain: String,
}

impl NetworkConnection {
    pub fn new(scheme: &str) -> Self {
        Self {
            scheme: if is_supported_scheme(scheme) {
                scheme.to_ascii_lowercase()
            } else {
                "smb".to_string()
            },
            server: String::new(),
            port: 0,
            path: String::new(),
            username: String::new(),
            domain: String::new(),
        }
    }

    pub fn normalized(mut self) -> Self {
        self.scheme = self.scheme.trim().to_ascii_lowercase();
        self.server = self
            .server
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        self.path = self
            .path
            .trim()
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        self.username = self.username.trim().to_string();
        self.domain = self.domain.trim().to_string();
        if self.scheme != "smb" {
            self.domain.clear();
        }
        self
    }

    /// Validate connection metadata before building a URI or saving it.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !is_supported_scheme(&self.scheme) {
            return Err("server_invalid");
        }
        if self.server.trim().is_empty() {
            return Err("server_required");
        }
        if self.server.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '/' | '\\' | '?' | '#' | '@' | ';' | '[' | ']' | '%')
        }) {
            return Err("server_invalid");
        }
        // A colon is only valid in an IPv6 literal (host:port is split before
        // validation by the dialog / URI parser).
        if self.server.contains(':') {
            let ipv6_like = self
                .server
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.');
            if !ipv6_like || self.server.matches(':').count() < 2 {
                return Err("server_invalid");
            }
        }
        Ok(())
    }

    pub fn uri(&self) -> String {
        let conn = self.clone().normalized();
        let scheme = conn.scheme.as_str();
        let mut uri = format!("{scheme}://");
        if !conn.username.is_empty() {
            if scheme == "smb" && !conn.domain.is_empty() {
                uri.push_str(&encode_component(&conn.domain));
                uri.push(';');
            }
            uri.push_str(&encode_component(&conn.username));
            uri.push('@');
        }
        if conn.server.contains(':') {
            uri.push('[');
            uri.push_str(&conn.server);
            uri.push(']');
        } else {
            uri.push_str(&conn.server);
        }
        if conn.port != 0 {
            uri.push(':');
            uri.push_str(&conn.port.to_string());
        }
        uri.push('/');
        if !conn.path.is_empty() {
            let path = conn
                .path
                .split('/')
                .filter(|s| !s.is_empty())
                .map(encode_component)
                .collect::<Vec<_>>()
                .join("/");
            uri.push_str(&path);
        }
        uri
    }

    pub fn display_label(&self) -> String {
        let conn = self.clone().normalized();
        let mut label = String::new();
        if !conn.username.is_empty() {
            if conn.scheme == "smb" && !conn.domain.is_empty() {
                label.push_str(&conn.domain);
                label.push(';');
            }
            label.push_str(&conn.username);
            label.push('@');
        }
        label.push_str(&conn.server);
        if conn.port != 0 {
            label.push(':');
            label.push_str(&conn.port.to_string());
        }
        if !conn.path.is_empty() {
            label.push('/');
            label.push_str(&conn.path);
        }
        label
    }

    pub fn tooltip(&self) -> String {
        format!("{}\n{}", i18n::tr(proto_key(&self.scheme)), self.uri())
    }

    pub fn protocol_label(&self) -> &'static str {
        i18n::tr(proto_key(&self.scheme))
    }

    /// Parse a supported remote URI such as `smb://user@nas/media` or
    /// `sftp://host/home/user`. Returns `None` for unsupported schemes.
    pub fn parse_uri(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let (scheme_raw, rest) = raw.split_once("://")?;
        let scheme = scheme_raw.to_ascii_lowercase();
        if !is_supported_scheme(&scheme) {
            return None;
        }
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let (authority, path_raw) = match rest.split_once('/') {
            Some((a, p)) => (a, p),
            None => (rest, ""),
        };
        if authority.is_empty() {
            return None;
        }
        let (userinfo, hostport) = match authority.rsplit_once('@') {
            Some((u, h)) => (Some(u), h),
            None => (None, authority),
        };
        // Passwords are never stored or passed along in the URI: a user:pass
        // authority becomes just the username and GVfs prompts for the secret
        // through the system mount dialog.
        let userinfo = userinfo.filter(|u| !u.is_empty());
        let userinfo = userinfo.map(|u| u.split(':').next().unwrap_or(""));
        let (username, domain) = match userinfo {
            Some(u) if scheme == "smb" => match u.split_once(';') {
                Some((d, n)) => (percent_decode(n), percent_decode(d)),
                None => (percent_decode(u), String::new()),
            },
            Some(u) => (percent_decode(u), String::new()),
            None => (String::new(), String::new()),
        };
        let (server, port) = split_host_port(hostport)?;
        if server.is_empty() {
            return None;
        }
        let path = path_raw
            .split('/')
            .filter(|s| !s.is_empty())
            .map(percent_decode)
            .collect::<Vec<_>>()
            .join("/");
        Some(
            Self {
                scheme,
                server,
                port,
                path,
                username,
                domain,
            }
            .normalized(),
        )
    }

    fn effective_port(&self) -> u16 {
        if self.port != 0 {
            self.port
        } else {
            default_port(&self.scheme)
        }
    }

    /// True when two connections point at the same server/share endpoint.
    pub fn same_endpoint(&self, other: &Self) -> bool {
        let a = self.clone().normalized();
        let b = other.clone().normalized();
        if a.scheme != b.scheme
            || !a.server.eq_ignore_ascii_case(&b.server)
            || a.effective_port() != b.effective_port()
        {
            return false;
        }
        if !a.username.is_empty()
            && !b.username.is_empty()
            && if a.scheme == "smb" {
                !a.username.eq_ignore_ascii_case(&b.username)
            } else {
                a.username != b.username
            }
        {
            return false;
        }
        if a.scheme == "smb" {
            let a_share = a.path.split('/').next().unwrap_or("");
            let b_share = b.path.split('/').next().unwrap_or("");
            if !a_share.is_empty()
                && !b_share.is_empty()
                && !a_share.eq_ignore_ascii_case(b_share)
            {
                return false;
            }
        }
        true
    }
}

pub fn is_supported_scheme(scheme: &str) -> bool {
    SCHEMES.iter().any(|s| scheme.eq_ignore_ascii_case(s))
}

/// True for URIs handled by the network connection code (including schemes
/// the dialog does not create itself but GIO can mount).
pub fn is_remote_uri(raw: &str) -> bool {
    let Some((scheme, rest)) = raw.trim().split_once("://") else {
        return false;
    };
    !rest.is_empty()
        && matches!(
            scheme.to_ascii_lowercase().as_str(),
            "smb" | "sftp" | "ftp" | "ftps" | "dav" | "davs" | "nfs" | "afp"
        )
}

pub fn proto_key(scheme: &str) -> &'static str {
    match scheme {
        "sftp" => "proto_sftp",
        "ftp" => "proto_ftp",
        "dav" => "proto_dav",
        "davs" => "proto_davs",
        _ => "proto_smb",
    }
}

fn default_port(scheme: &str) -> u16 {
    match scheme {
        "sftp" => 22,
        "ftp" => 21,
        "dav" => 80,
        "davs" => 443,
        _ => 445,
    }
}

fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Split `host:port`, `[ipv6]:port`, `[ipv6]` or a bare `host`/`ipv6`.
fn split_host_port(raw: &str) -> Option<(String, u16)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = rest[..end].to_string();
        let tail = &rest[end + 1..];
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.trim().parse::<u16>().ok()?
        } else if tail.is_empty() {
            0
        } else {
            return None;
        };
        return Some((host, port));
    }
    if raw.matches(':').count() == 1 {
        let (host, p) = raw.rsplit_once(':')?;
        if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) {
            let port = p.parse::<u16>().ok()?;
            return Some((host.to_string(), port));
        }
    }
    Some((raw.to_string(), 0))
}

/// Split a `host:port` typed into the Server field. IPv6 literals (with more
/// than one colon, bracketed or bare) keep their host intact and may carry a
/// port when bracketed, e.g. `[::1]:2222`.
fn split_server_field(raw: &str) -> (String, Option<u16>) {
    let raw = raw.trim();
    if raw.starts_with('[') {
        return match split_host_port(raw) {
            Some((host, port)) => (host, (port != 0).then_some(port)),
            None => (raw.to_string(), None),
        };
    }
    if raw.matches(':').count() == 1 {
        if let Some((host, port)) = split_host_port(raw) {
            if port != 0 {
                return (host, Some(port));
            }
        }
    }
    (raw.to_string(), None)
}

// ---------------------------------------------------------------------------
// Saved connections (metadata only — never passwords)
// ---------------------------------------------------------------------------

pub fn connections_file() -> PathBuf {
    glib::user_config_dir()
        .join("parvaz")
        .join("connections.conf")
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub fn serialize_connections(conns: &[NetworkConnection]) -> String {
    let mut out = String::new();
    for conn in conns {
        let c = conn.clone().normalized();
        if c.validate().is_err() {
            continue;
        }
        let fields = [
            c.scheme,
            c.server,
            c.port.to_string(),
            c.path,
            c.username,
            c.domain,
        ];
        let line = fields
            .iter()
            .map(|f| escape_field(f))
            .collect::<Vec<_>>()
            .join("\t");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

pub fn parse_connections(text: &str) -> Vec<NetworkConnection> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<String> = line.split('\t').map(unescape_field).collect();
        if fields.len() < 6 {
            continue;
        }
        let scheme = fields[0].trim().to_ascii_lowercase();
        if !is_supported_scheme(&scheme) || fields[1].trim().is_empty() {
            continue;
        }
        let port = fields[2].trim().parse::<u16>().unwrap_or(0);
        let conn = NetworkConnection {
            scheme,
            server: fields[1].clone(),
            port,
            path: fields[3].clone(),
            username: fields[4].clone(),
            domain: fields[5].clone(),
        }
        .normalized();
        if !out.iter().any(|existing: &NetworkConnection| existing == &conn) {
            out.push(conn);
        }
    }
    out
}

pub fn load_connections() -> Vec<NetworkConnection> {
    let text = std::fs::read_to_string(connections_file()).unwrap_or_default();
    parse_connections(&text)
}

pub fn save_connections(conns: &[NetworkConnection]) -> Result<(), String> {
    let path = connections_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("conf.tmp");
    let data = serialize_connections(conns);
    let write_result = {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut file| {
                let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
                file.write_all(data.as_bytes())
            })
    };
    if let Err(e) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Mounts and connecting
// ---------------------------------------------------------------------------

fn gvfs_component(path: &Path) -> Option<String> {
    let gvfs = glib::user_runtime_dir().join("gvfs");
    let rel = path.strip_prefix(&gvfs).ok()?;
    match rel.components().next()? {
        std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
        _ => None,
    }
}

fn mount_candidates(mount: &gio::Mount) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(volume) = mount.volume() {
        if let Some(root) = volume.activation_root() {
            let uri = root.uri().to_string();
            if is_remote_uri(&uri) && !out.contains(&uri) {
                out.push(uri);
            }
        }
    }
    if let Some(root) = mount.root().path() {
        if let Some(id) = gvfs_component(&root) {
            let decoded = devices::decode_gvfs_id(&id);
            if is_remote_uri(&decoded) && !out.contains(&decoded) {
                out.push(decoded);
            }
        }
    }
    out
}

fn find_mount(conn: &NetworkConnection) -> Option<gio::Mount> {
    let monitor = gio::VolumeMonitor::get();
    for mount in monitor.mounts() {
        let matches = mount_candidates(&mount).iter().any(|uri| {
            NetworkConnection::parse_uri(uri)
                .map(|candidate| conn.same_endpoint(&candidate))
                .unwrap_or(false)
        });
        if matches {
            return Some(mount);
        }
    }
    None
}

pub fn mount_root(conn: &NetworkConnection) -> Option<PathBuf> {
    let mount = find_mount(conn)?;
    mount.root().path()
}

fn resolve_subpath(conn: &NetworkConnection, root: &Path) -> PathBuf {
    let conn = conn.clone().normalized();
    let parts: Vec<&str> = conn.path.split('/').filter(|s| !s.is_empty()).collect();
    // For SMB the mount root already points at the share, so the first path
    // component (share name) must not be appended again.
    let skip = if conn.scheme == "smb" { 1 } else { 0 };
    let mut target = root.to_path_buf();
    for part in parts.iter().skip(skip) {
        target.push(part);
    }
    // If the saved sub-path no longer exists, fall back to the closest
    // existing ancestor inside this mount rather than failing outright.
    while target != root && !target.is_dir() {
        target.pop();
    }
    if target.is_dir() {
        target
    } else {
        root.to_path_buf()
    }
}

pub fn connection_matches_device(conn: &NetworkConnection, dev: &Device) -> bool {
    if dev.class != DeviceClass::Network {
        return false;
    }
    if NetworkConnection::parse_uri(&dev.detail)
        .map(|candidate| conn.same_endpoint(&candidate))
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(root) = dev.mount_path.as_deref() {
        if let Some(id) = gvfs_component(root) {
            if NetworkConnection::parse_uri(&devices::decode_gvfs_id(&id))
                .map(|candidate| conn.same_endpoint(&candidate))
                .unwrap_or(false)
            {
                return true;
            }
        }
    }
    false
}

/// Local path to open for a saved connection, if it is currently mounted.
pub fn connected_path(conn: &NetworkConnection, devices: &[Device]) -> Option<PathBuf> {
    for dev in devices {
        if dev.mount_path.is_some() && connection_matches_device(conn, dev) {
            if let Some(root) = dev.mount_path.as_deref() {
                return Some(resolve_subpath(conn, root));
            }
        }
    }
    mount_root(conn).map(|root| resolve_subpath(conn, &root))
}

/// True when `location` is inside the mount backing a saved connection.
pub fn location_in_connection(conn: &NetworkConnection, location: &Path) -> bool {
    let Some(root) = mount_root(conn) else {
        return false;
    };
    location.starts_with(root)
}

fn path_after_mount(conn: &NetworkConnection, file: &gio::File) -> Option<PathBuf> {
    if let Some(root) = mount_root(conn) {
        return Some(resolve_subpath(conn, &root));
    }
    if let Ok(mount) = file.find_enclosing_mount(None::<&gio::Cancellable>) {
        if let Some(root) = mount.root().path() {
            return Some(resolve_subpath(conn, &root));
        }
    }
    if let Some(path) = file.path() {
        if path.is_dir() {
            return Some(path);
        }
    }
    None
}

pub fn activate_connection(app: &Rc<AppState>, conn: &NetworkConnection) {
    let devices = app.sidebar.device_list();
    if let Some(path) = connected_path(conn, &devices) {
        app.navigate_active(Location::Local(path));
        return;
    }
    mount_connection(app, conn);
}

pub fn mount_connection(app: &Rc<AppState>, conn: &NetworkConnection) {
    let devices = app.sidebar.device_list();
    if let Some(path) = connected_path(conn, &devices) {
        app.navigate_active(Location::Local(path));
        return;
    }
    if let Err(key) = conn.validate() {
        app.toast(i18n::tr(key));
        return;
    }
    let label = conn.display_label();
    app.toast(&i18n::connecting_to(&label));
    let file = gio::File::for_uri(&conn.uri());
    let file_cb = file.clone();
    let op = gtk::MountOperation::new(Some(&app.window));
    if !conn.username.is_empty() {
        op.set_username(Some(&conn.username));
    }
    if !conn.domain.is_empty() {
        op.set_domain(Some(&conn.domain));
    }
    let weak = Rc::downgrade(app);
    let conn = conn.clone();
    file.mount_enclosing_volume(
        gio::MountMountFlags::NONE,
        Some(&op),
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            match res {
                Ok(()) => {
                    app.sidebar.rebuild();
                    let target = path_after_mount(&conn, &file_cb).or_else(|| {
                        let devices = app.sidebar.device_list();
                        connected_path(&conn, &devices)
                    });
                    app.toast(&i18n::connected_to(&conn.display_label()));
                    if let Some(path) = target {
                        app.navigate_active(Location::Local(path));
                    }
                }
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("connection_failed"),
                        devices::plain_error(&e)
                    ));
                }
            }
        },
    );
}

pub fn disconnect_connection(app: &Rc<AppState>, conn: &NetworkConnection) {
    let Some(mount) = find_mount(conn) else {
        // The monitor may not have caught up yet; ask the sidebar's cached
        // device list as a fallback.
        let devices = app.sidebar.device_list();
        if let Some(dev) = devices
            .iter()
            .find(|d| d.mount_path.is_some() && connection_matches_device(conn, d))
        {
            devices::unmount_device(app, dev);
        }
        return;
    };
    let weak = Rc::downgrade(app);
    let label = conn.display_label();
    let root = mount.root().path();
    let op = gtk::MountOperation::new(Some(&app.window));
    mount.unmount_with_operation(
        gio::MountUnmountFlags::NONE,
        Some(&op),
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            match res {
                Ok(()) => {
                    if let Some(root) = &root {
                        app.leave_unmounted_mount(root);
                    }
                    app.sidebar.rebuild();
                    app.toast(&i18n::disconnected_from(&label));
                }
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("disconnect_failed"),
                        devices::plain_error(&e)
                    ));
                }
            }
        },
    );
}

/// Strip credentials from a URI before showing it in toasts/tooltips.
fn display_safe_uri(uri: &str) -> String {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return uri.to_string();
    };
    let (authority, tail) = match rest.split_once('/') {
        Some((a, t)) => (a, format!("/{t}")),
        None => (rest, String::new()),
    };
    let safe_authority = match authority.rsplit_once('@') {
        Some((userinfo, host)) => {
            let user = userinfo
                .split(';')
                .map(|part| part.split(':').next().unwrap_or(""))
                .collect::<Vec<_>>()
                .join(";");
            if user.is_empty() {
                host.to_string()
            } else {
                format!("{user}@{host}")
            }
        }
        None => authority.to_string(),
    };
    format!("{scheme}://{safe_authority}{tail}")
}

/// Mount and navigate to a remote URI entered in the location bar.
pub fn open_uri(app: &Rc<AppState>, raw: &str) {
    if let Some(conn) = NetworkConnection::parse_uri(raw) {
        mount_connection(app, &conn);
        return;
    }
    let uri = raw.trim();
    let Some((scheme, _)) = uri.split_once("://") else {
        app.toast(i18n::tr("file_not_found"));
        return;
    };
    if is_supported_scheme(scheme.trim()) {
        // One of our dialog protocols, but the address itself is incomplete
        // or malformed (for example a missing server).
        app.toast(i18n::tr("server_invalid"));
        return;
    }
    // GIO may support additional schemes (e.g. nfs://, afp://) even if the
    // dialog does not create them.
    if !is_remote_uri(uri) {
        app.toast(i18n::tr("file_not_found"));
        return;
    }
    let label = display_safe_uri(uri);
    app.toast(&i18n::connecting_to(&label));
    let file = gio::File::for_uri(uri);
    let file_cb = file.clone();
    let op = gtk::MountOperation::new(Some(&app.window));
    let weak = Rc::downgrade(app);
    file.mount_enclosing_volume(
        gio::MountMountFlags::NONE,
        Some(&op),
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            match res {
                Ok(()) => {
                    app.sidebar.rebuild();
                    let target = file_cb
                        .path()
                        .filter(|p| p.is_dir())
                        .or_else(|| {
                            file_cb
                                .find_enclosing_mount(None::<&gio::Cancellable>)
                                .ok()
                                .and_then(|m| m.root().path())
                        });
                    app.toast(&i18n::connected_to(&label));
                    if let Some(path) = target {
                        app.navigate_active(Location::Local(path));
                    }
                }
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("connection_failed"),
                        devices::plain_error(&e)
                    ));
                }
            }
        },
    );
}

// ---------------------------------------------------------------------------
// Local network discovery (Avahi / DNS-SD over mDNS)
// ---------------------------------------------------------------------------

/// A shared service discovered on the local network through Avahi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanService {
    /// One of the supported network schemes (`smb`, `sftp`, `ftp`, `dav`, `davs`).
    pub scheme: String,
    /// Service instance name advertised through DNS-SD (e.g. `NAS`).
    pub name: String,
    /// Resolved host name (usually ending in `.local`).
    pub host: String,
    /// Resolved IP address (IPv4 preferred when both families are advertised).
    pub address: String,
    /// Non-default port; 0 means the protocol's default port.
    pub port: u16,
}

impl LanService {
    pub fn protocol_label(&self) -> &'static str {
        i18n::tr(proto_key(&self.scheme))
    }

    /// Friendly host label: advertised hostname, falling back to the address.
    pub fn host_label(&self) -> String {
        if !self.host.is_empty() {
            self.host.clone()
        } else {
            self.address.clone()
        }
    }

    pub fn icon_name(&self) -> &'static str {
        if self.scheme == "smb" {
            "folder-remote-symbolic"
        } else {
            "network-server-symbolic"
        }
    }

    /// Connection used to mount this service. The numeric address is preferred
    /// over the `.local` hostname so mounting does not depend on mDNS name
    /// resolution in GVfs.
    pub fn connection(&self) -> NetworkConnection {
        let server = if !self.address.is_empty() {
            self.address.clone()
        } else {
            self.host.clone()
        };
        NetworkConnection {
            scheme: self.scheme.clone(),
            server,
            port: self.port,
            path: String::new(),
            username: String::new(),
            domain: String::new(),
        }
        .normalized()
    }

    pub fn uri(&self) -> String {
        self.connection().uri()
    }

    pub fn tooltip(&self) -> String {
        let place =
            if self.host.is_empty() || self.address.is_empty() || self.host == self.address {
                self.host_label()
            } else {
                format!("{} · {}", self.host, self.address)
            };
        format!("{}\n{}\n{}", self.protocol_label(), place, self.uri())
    }
}

/// State of the background LAN scan shown in the sidebar, overview and
/// dedicated network page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LanState {
    Scanning,
    Ready(Vec<LanService>),
    Unavailable,
    Failed(String),
}

impl LanState {
    pub fn is_scanning(&self) -> bool {
        matches!(self, LanState::Scanning)
    }

    /// Short one-line summary for sidebar captions and status bars.
    pub fn status_text(&self) -> String {
        match self {
            LanState::Scanning => i18n::tr("scanning_network").to_string(),
            LanState::Ready(list) if list.is_empty() => i18n::tr("no_lan_services").to_string(),
            LanState::Ready(list) => i18n::lan_services_found(list.len()),
            LanState::Unavailable => i18n::tr("lan_unavailable").to_string(),
            LanState::Failed(_) => i18n::tr("lan_scan_failed").to_string(),
        }
    }
}

/// Map a DNS-SD service type to the scheme used by Parvaz/GVfs.
pub fn service_type_scheme(service_type: &str) -> Option<&'static str> {
    let t = service_type.trim().trim_end_matches('.').to_ascii_lowercase();
    match t.as_str() {
        "_smb._tcp" | "_workstation._tcp" => Some("smb"),
        "_sftp-ssh._tcp" => Some("sftp"),
        "_ftp._tcp" => Some("ftp"),
        "_webdav._tcp" => Some("dav"),
        "_webdavs._tcp" => Some("davs"),
        _ => None,
    }
}

/// Split an `avahi-browse -p` line on unescaped semicolons. Avahi escapes `;`
/// and `\` with a backslash and encodes some bytes as `\ddd`.
fn split_avahi_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(&next) = chars.peek() else {
                    cur.push('\\');
                    break;
                };
                if next == ';' || next == '\\' {
                    cur.push(next);
                    chars.next();
                } else if next.is_ascii_digit() {
                    let mut digits = String::new();
                    for _ in 0..3 {
                        match chars.peek() {
                            Some(&d) if d.is_ascii_digit() => {
                                digits.push(d);
                                chars.next();
                            }
                            _ => break,
                        }
                    }
                    if digits.len() == 3 {
                        if let Ok(byte) = digits.parse::<u8>() {
                            cur.push(byte as char);
                            continue;
                        }
                    }
                    cur.push('\\');
                    cur.push_str(&digits);
                } else {
                    cur.push('\\');
                }
            }
            ';' => fields.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    fields.push(cur);
    fields
}

/// Parse `avahi-browse -artp` parsable output into deduplicated services.
///
/// Only fully resolved (`=`) lines for supported service types are kept.
/// Duplicate IPv4/IPv6 entries and services advertised both as `_smb._tcp`
/// and `_workstation._tcp` collapse into one entry; IPv4 and the dedicated
/// `_smb._tcp` record win when both are present. Default ports are omitted
/// from the resulting connection (port 0) and only non-default advertised
/// ports are preserved.
pub fn parse_avahi_browse(text: &str) -> Vec<LanService> {
    struct Candidate {
        svc: LanService,
        ipv4: bool,
        workstation: bool,
    }
    let mut found: Vec<Candidate> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches(['\r', '\n']);
        if !line.starts_with('=') {
            continue;
        }
        let fields = split_avahi_fields(line);
        if fields.len() < 9 {
            continue;
        }
        let proto = fields[2].trim();
        let is_ipv4 = proto.eq_ignore_ascii_case("IPv4");
        let is_ipv6 = proto.eq_ignore_ascii_case("IPv6");
        if !is_ipv4 && !is_ipv6 {
            continue;
        }
        let service_type = fields[4].trim();
        let Some(scheme) = service_type_scheme(service_type) else {
            continue;
        };
        let is_workstation = service_type
            .trim_end_matches('.')
            .eq_ignore_ascii_case("_workstation._tcp");
        let mut name = fields[3].trim().trim_end_matches('.').to_string();
        let host = fields[6].trim().trim_end_matches('.').to_string();
        let address = fields[7]
            .trim()
            .split('%')
            .next()
            .unwrap_or("")
            .to_string();
        if address.is_empty() {
            continue;
        }
        let address_ok = if is_ipv4 {
            address.parse::<std::net::Ipv4Addr>().is_ok()
        } else {
            address.parse::<std::net::Ipv6Addr>().is_ok()
        };
        if !address_ok {
            continue;
        }
        let advertised_port = fields[8].trim().parse::<u16>().unwrap_or(0);
        if advertised_port == 0 {
            continue;
        }
        if name.is_empty() {
            name = if !host.is_empty() {
                host.clone()
            } else {
                address.clone()
            };
        }
        let default = default_port(scheme);
        let port = if advertised_port == default || (is_workstation && advertised_port == 139) {
            0
        } else {
            advertised_port
        };
        let svc = LanService {
            scheme: scheme.to_string(),
            name,
            host,
            address,
            port,
        };
        let key = if !svc.host.is_empty() {
            svc.host.to_ascii_lowercase()
        } else {
            svc.name.to_ascii_lowercase()
        };
        if let Some(existing) = found.iter_mut().find(|c| {
            let existing_key = if !c.svc.host.is_empty() {
                c.svc.host.to_ascii_lowercase()
            } else {
                c.svc.name.to_ascii_lowercase()
            };
            c.svc.scheme == svc.scheme && existing_key == key
        }) {
            let better = (is_ipv4 && !existing.ipv4)
                || (is_ipv4 == existing.ipv4 && !is_workstation && existing.workstation);
            if better {
                existing.svc = svc;
                existing.ipv4 = is_ipv4;
                existing.workstation = is_workstation;
            }
        } else {
            found.push(Candidate {
                svc,
                ipv4: is_ipv4,
                workstation: is_workstation,
            });
        }
    }
    let mut services: Vec<LanService> = found.into_iter().map(|c| c.svc).collect();
    services.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.scheme.cmp(&b.scheme))
            .then_with(|| a.host.cmp(&b.host))
    });
    services
}

fn classify_avahi_result(
    success: bool,
    code: Option<i32>,
    stdout: &str,
    stderr: &str,
) -> LanState {
    let stderr = stderr.trim();
    let lower = stderr.to_ascii_lowercase();
    if !success {
        if code == Some(127)
            || lower.contains("no such file")
            || lower.contains("daemon not running")
            || lower.contains("failed to create client")
            || lower.contains("connection refused")
        {
            return LanState::Unavailable;
        }
        let services = parse_avahi_browse(stdout);
        if !services.is_empty() {
            return LanState::Ready(services);
        }
        if code == Some(124) {
            return LanState::Failed("avahi-browse timed out".to_string());
        }
        return LanState::Failed(if stderr.is_empty() {
            format!("avahi-browse exited with status {}", code.unwrap_or(-1))
        } else {
            stderr.to_string()
        });
    }
    LanState::Ready(parse_avahi_browse(stdout))
}

/// Run `avahi-browse -artp` (bounded by a 6 second timeout) and parse the
/// result. Blocks the calling thread; call from a worker thread.
pub fn scan_lan() -> LanState {
    use std::process::Command;
    let output = match Command::new("timeout")
        .args(["--kill-after=1s", "6s", "avahi-browse", "-artp"])
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            match Command::new("avahi-browse").args(["-artp"]).output() {
                Ok(out) => out,
                Err(e2) if e2.kind() == std::io::ErrorKind::NotFound => {
                    return LanState::Unavailable;
                }
                Err(e2) => return LanState::Failed(e2.to_string()),
            }
        }
        Err(e) => return LanState::Failed(e.to_string()),
    };
    classify_avahi_result(
        output.status.success(),
        output.status.code(),
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    )
}

// ---------------------------------------------------------------------------
// Sidebar context menu
// ---------------------------------------------------------------------------

pub fn show_connection_menu(
    widget: &impl IsA<gtk::Widget>,
    conn: &NetworkConnection,
    app: &Weak<AppState>,
    x: f64,
    y: f64,
) {
    let connected = app
        .upgrade()
        .map(|a| {
            let devices = a.sidebar.device_list();
            connected_path(conn, &devices).is_some()
        })
        .unwrap_or(false);
    let menu = gio::Menu::new();
    if connected {
        menu.append(Some(i18n::tr("open")), Some("net.open"));
        menu.append(Some(i18n::tr("disconnect")), Some("net.disconnect"));
    } else {
        menu.append(Some(i18n::tr("connect")), Some("net.connect"));
    }
    menu.append(Some(i18n::tr("edit_connection")), Some("net.edit"));
    menu.append(Some(i18n::tr("remove_connection")), Some("net.remove"));

    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_has_arrow(false);
    popover.add_css_class("parvaz-context-menu");

    let group = gio::SimpleActionGroup::new();
    {
        let action = gio::SimpleAction::new("open", None);
        let weak = app.clone();
        let conn = conn.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                activate_connection(&a, &conn);
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("connect", None);
        let weak = app.clone();
        let conn = conn.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                mount_connection(&a, &conn);
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("disconnect", None);
        let weak = app.clone();
        let conn = conn.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                disconnect_connection(&a, &conn);
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("edit", None);
        let weak = app.clone();
        let conn = conn.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                show_connect_dialog(&a, Some(conn.clone()));
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("remove", None);
        let weak = app.clone();
        let conn = conn.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                a.sidebar.remove_connection(&conn);
                a.toast(i18n::tr("connection_removed"));
            }
        });
        group.add_action(&action);
    }
    popover.insert_action_group("net", Some(&group));
    popover.set_parent(widget);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || {
            if p.parent().is_some() {
                p.unparent();
            }
        });
    });
    popover.popup();
}

// ---------------------------------------------------------------------------
// Connect to Server dialog
// ---------------------------------------------------------------------------

fn entry_row(title: &str, text: &str) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_title(title);
    row.set_text(text);
    row.set_activates_default(true);
    row
}

pub fn show_connect_dialog(app: &Rc<AppState>, editing: Option<NetworkConnection>) {
    let initial = editing
        .as_ref()
        .cloned()
        .unwrap_or_else(|| NetworkConnection::new("smb"));

    let window = adw::Window::new();
    window.set_title(Some(i18n::tr("connect_server_title")));
    window.set_transient_for(Some(&app.window));
    window.set_modal(true);
    window.set_default_size(560, 640);
    window.add_css_class("parvaz-window");
    window.add_css_class("parvaz-connect-window");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(
        i18n::tr("connect_server_title"),
        "",
    )));
    let cancel_btn = gtk::Button::with_label(i18n::tr("cancel"));
    cancel_btn.add_css_class("flat");
    header.pack_start(&cancel_btn);
    let connect_btn = gtk::Button::with_label(i18n::tr("connect"));
    connect_btn.add_css_class("suggested-action");
    connect_btn.set_receives_default(true);
    header.pack_end(&connect_btn);
    toolbar.add_top_bar(&header);
    window.set_default_widget(Some(&connect_btn));

    let toast_overlay = adw::ToastOverlay::new();
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    group.set_title(i18n::tr("connect_server_title"));
    group.set_description(Some(i18n::tr("password_note")));

    let proto_row = adw::ComboRow::new();
    proto_row.set_title(i18n::tr("protocol"));
    let proto_options: Vec<&str> = SCHEMES.iter().map(|s| i18n::tr(proto_key(s))).collect();
    let proto_model = gtk::StringList::new(&proto_options);
    proto_row.set_model(Some(&proto_model));
    let expr = gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    );
    proto_row.set_expression(Some(&expr));
    let initial_scheme_index = SCHEMES
        .iter()
        .position(|s| *s == initial.scheme)
        .unwrap_or(0) as u32;
    proto_row.set_selected(initial_scheme_index);
    group.add(&proto_row);

    let server_row = entry_row(i18n::tr("server"), &initial.server);
    group.add(&server_row);

    let initial_port = if initial.port == 0 {
        String::new()
    } else {
        initial.port.to_string()
    };
    let port_row = entry_row(i18n::tr("port_optional"), &initial_port);
    port_row.set_input_purpose(gtk::InputPurpose::Digits);
    group.add(&port_row);

    let share_row = entry_row(
        if initial.scheme == "smb" {
            i18n::tr("smb_share_optional")
        } else {
            i18n::tr("remote_path_optional")
        },
        &initial.path,
    );
    group.add(&share_row);

    let user_row = entry_row(i18n::tr("username_optional"), &initial.username);
    group.add(&user_row);

    let domain_row = entry_row(i18n::tr("domain_optional"), &initial.domain);
    domain_row.set_visible(initial.scheme == "smb");
    group.add(&domain_row);

    let save_row = adw::SwitchRow::new();
    save_row.set_title(i18n::tr("save_in_sidebar"));
    save_row.set_active(true);
    group.add(&save_row);

    page.add(&group);
    toolbar.set_content(Some(&page));
    toast_overlay.set_child(Some(&toolbar));
    window.set_content(Some(&toast_overlay));

    // Update labels/visibility when the protocol changes.
    {
        let share_row = share_row.clone();
        let domain_row = domain_row.clone();
        proto_row.connect_selected_notify(move |row| {
            let scheme = SCHEMES.get(row.selected() as usize).copied().unwrap_or("smb");
            share_row.set_title(if scheme == "smb" {
                i18n::tr("smb_share_optional")
            } else {
                i18n::tr("remote_path_optional")
            });
            domain_row.set_visible(scheme == "smb");
        });
    }
    {
        let window = window.clone();
        cancel_btn.connect_clicked(move |_| window.close());
    }
    {
        let weak = Rc::downgrade(app);
        let window = window.clone();
        let toast_overlay = toast_overlay.clone();
        let proto_row = proto_row.clone();
        let server_row = server_row.clone();
        let port_row = port_row.clone();
        let share_row = share_row.clone();
        let user_row = user_row.clone();
        let domain_row = domain_row.clone();
        let save_row = save_row.clone();
        let editing_old = editing.clone();
        connect_btn.connect_clicked(move |_| {
            let Some(app) = weak.upgrade() else { return };
            let scheme = SCHEMES
                .get(proto_row.selected() as usize)
                .copied()
                .unwrap_or("smb")
                .to_string();
            let (server, embedded_port) = split_server_field(&server_row.text());
            let port_text = port_row.text().trim().to_string();
            let port = if port_text.is_empty() {
                embedded_port.unwrap_or(0)
            } else {
                match port_text.parse::<u16>() {
                    Ok(p) if p > 0 => p,
                    _ => {
                        toast_overlay.add_toast(adw::Toast::new(i18n::tr("port_invalid")));
                        return;
                    }
                }
            };
            let domain = if scheme == "smb" {
                domain_row.text().to_string()
            } else {
                String::new()
            };
            let conn = NetworkConnection {
                scheme,
                server,
                port,
                path: share_row.text().to_string(),
                username: user_row.text().to_string(),
                domain,
            }
            .normalized();
            if let Err(key) = conn.validate() {
                toast_overlay.add_toast(adw::Toast::new(i18n::tr(key)));
                return;
            }
            if save_row.is_active() {
                app.sidebar.upsert_connection(conn.clone(), editing_old.as_ref());
            } else if let Some(old) = &editing_old {
                app.sidebar.remove_connection(old);
            }
            window.close();
            mount_connection(&app, &conn);
        });
    }

    let focus_row = server_row.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || {
        if focus_row.root().is_some() {
            focus_row.grab_focus();
        }
    });
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_encoded_smb_and_sftp_uris() {
        let smb = NetworkConnection {
            scheme: "smb".into(),
            server: "nas.local".into(),
            port: 445,
            path: "Media/My Files".into(),
            username: "ali".into(),
            domain: "CORP".into(),
        };
        assert_eq!(smb.uri(), "smb://CORP;ali@nas.local:445/Media/My%20Files");
        let parsed = NetworkConnection::parse_uri(&smb.uri()).unwrap();
        assert_eq!(parsed, smb.clone().normalized());
        assert_eq!(smb.display_label(), "CORP;ali@nas.local:445/Media/My Files");

        let sftp = NetworkConnection {
            scheme: "sftp".into(),
            server: "server.example".into(),
            port: 0,
            path: "/home/ali/My Docs/".into(),
            username: "ali".into(),
            domain: "ignored".into(),
        };
        assert_eq!(
            sftp.uri(),
            "sftp://ali@server.example/home/ali/My%20Docs"
        );
        let parsed = NetworkConnection::parse_uri(&sftp.uri()).unwrap();
        assert_eq!(parsed.scheme, "sftp");
        assert_eq!(parsed.server, "server.example");
        assert_eq!(parsed.path, "home/ali/My Docs");
        assert_eq!(parsed.username, "ali");
        assert!(parsed.domain.is_empty());
        assert_eq!(parsed.port, 0);
    }

    #[test]
    fn parses_bracketed_ipv6_and_rejects_other_schemes() {
        let parsed = NetworkConnection::parse_uri("sftp://[::1]:2222/tmp").unwrap();
        assert_eq!(parsed.server, "::1");
        assert_eq!(parsed.port, 2222);
        assert_eq!(parsed.path, "tmp");
        assert_eq!(parsed.uri(), "sftp://[::1]:2222/tmp");
        assert!(NetworkConnection::parse_uri("https://example.com").is_none());
        assert!(NetworkConnection::parse_uri("smb:///share").is_none());
        assert!(is_remote_uri("smb://nas/share"));
        assert!(is_remote_uri("sftp://host/"));
        assert!(!is_remote_uri("file:///tmp"));
    }

    #[test]
    fn validates_server_fields_and_splits_embedded_port() {
        let mut conn = NetworkConnection::new("smb");
        assert_eq!(conn.validate(), Err("server_required"));
        conn.server = "bad host".into();
        assert_eq!(conn.validate(), Err("server_invalid"));
        conn.server = "nas".into();
        assert_eq!(conn.validate(), Ok(()));

        assert_eq!(split_server_field("nas:2222"), ("nas".into(), Some(2222)));
        assert_eq!(split_server_field("nas"), ("nas".into(), None));
        assert_eq!(split_server_field("[::1]"), ("::1".into(), None));
        assert_eq!(
            split_server_field("[::1]:2222"),
            ("::1".into(), Some(2222))
        );
        assert_eq!(split_server_field("::1"), ("::1".into(), None));
    }

    #[test]
    fn endpoint_matching_accounts_for_default_ports_and_smb_shares() {
        let smb = NetworkConnection {
            scheme: "smb".into(),
            server: "NAS".into(),
            port: 0,
            path: "media".into(),
            username: "ali".into(),
            domain: "".into(),
        };
        let other = NetworkConnection {
            scheme: "smb".into(),
            server: "nas".into(),
            port: 445,
            path: "media/Photos".into(),
            username: "ali".into(),
            domain: "".into(),
        };
        assert!(smb.same_endpoint(&other));

        let other_share = NetworkConnection {
            path: "backup".into(),
            ..other.clone()
        };
        assert!(!smb.same_endpoint(&other_share));

        let other_user = NetworkConnection {
            username: "bob".into(),
            ..other.clone()
        };
        assert!(!smb.same_endpoint(&other_user));

        let smb_case = NetworkConnection {
            server: "nas".into(),
            username: "ALI".into(),
            path: "MEDIA".into(),
            ..other.clone()
        };
        assert!(smb.same_endpoint(&smb_case));

        let sftp = NetworkConnection {
            scheme: "sftp".into(),
            server: "nas".into(),
            port: 22,
            path: "home/ali".into(),
            username: "ali".into(),
            domain: "".into(),
        };
        let sftp_default = NetworkConnection {
            port: 0,
            ..sftp.clone()
        };
        assert!(sftp.same_endpoint(&sftp_default));
        assert!(!smb.same_endpoint(&sftp));
    }

    #[test]
    fn connection_store_escapes_fields_without_passwords() {
        let conns = vec![
            NetworkConnection {
                scheme: "smb".into(),
                server: "nas".into(),
                port: 445,
                path: "Media\t2026".into(),
                username: "ali\\x".into(),
                domain: "CORP".into(),
            },
            NetworkConnection {
                scheme: "davs".into(),
                server: "cloud.example".into(),
                port: 443,
                path: "remote.php/dav/files/علی".into(),
                username: "ali".into(),
                domain: "".into(),
            },
        ];
        let serialized = serialize_connections(&conns);
        assert!(!serialized.contains("password"));
        assert_eq!(parse_connections(&serialized), conns);
        assert!(parse_connections("http://bad\nbroken\tline\n").is_empty());

        let mut bad = NetworkConnection::new("sftp");
        bad.server = "bad host".into();
        assert!(serialize_connections(&[bad]).is_empty());
    }

    #[test]
    fn remote_uri_detection_covers_dialog_schemes() {
        for (scheme, key) in [
            ("smb", "proto_smb"),
            ("sftp", "proto_sftp"),
            ("ftp", "proto_ftp"),
            ("dav", "proto_dav"),
            ("davs", "proto_davs"),
        ] {
            assert!(is_supported_scheme(scheme));
            assert_eq!(proto_key(scheme), key);
        }
        assert!(!is_supported_scheme("http"));
        assert!(is_remote_uri("nfs://server/export"));
        assert!(is_remote_uri("afp://server/share"));
    }

    #[test]
    fn passwords_are_dropped_from_uris_and_safe_labels() {
        let parsed =
            NetworkConnection::parse_uri("smb://CORP;ali:s3cret@nas.local/media").unwrap();
        assert_eq!(parsed.username, "ali");
        assert_eq!(parsed.domain, "CORP");
        assert_eq!(parsed.server, "nas.local");
        assert!(!parsed.uri().contains("s3cret"));
        assert!(!parsed.display_label().contains("s3cret"));

        let parsed = NetworkConnection::parse_uri("sftp://ali:s3cret@host/tmp").unwrap();
        assert_eq!(parsed.username, "ali");
        assert!(!parsed.uri().contains("s3cret"));

        let safe = display_safe_uri("sftp://ali:s3cret@host/tmp");
        assert_eq!(safe, "sftp://ali@host/tmp");
        assert!(!safe.contains("s3cret"));
        assert_eq!(
            display_safe_uri("smb://CORP;ali:pw@nas/share"),
            "smb://CORP;ali@nas/share"
        );
    }

    #[test]
    fn invalid_connection_fields_are_rejected() {
        let mut conn = NetworkConnection::new("sftp");
        conn.server = "host;bad".into();
        assert_eq!(conn.validate(), Err("server_invalid"));
        conn.server = "host:22".into();
        assert_eq!(conn.validate(), Err("server_invalid"));
        conn.server = "[::1]".into();
        let normalized = conn.normalized();
        assert_eq!(normalized.server, "::1");
        assert_eq!(normalized.validate(), Ok(()));
        assert_eq!(normalized.uri(), "sftp://[::1]/");
    }

    #[test]
    fn lan_service_type_mapping_covers_supported_protocols() {
        assert_eq!(service_type_scheme("_smb._tcp"), Some("smb"));
        assert_eq!(service_type_scheme("_WORKSTATION._TCP."), Some("smb"));
        assert_eq!(service_type_scheme("_sftp-ssh._tcp"), Some("sftp"));
        assert_eq!(service_type_scheme("_ftp._tcp"), Some("ftp"));
        assert_eq!(service_type_scheme("_webdav._tcp"), Some("dav"));
        assert_eq!(service_type_scheme("_webdavs._tcp"), Some("davs"));
        assert_eq!(service_type_scheme("_http._tcp"), None);
        assert_eq!(service_type_scheme("_ipp._tcp"), None);
        assert_eq!(service_type_scheme("_afpovertcp._tcp"), None);
    }

    #[test]
    fn parses_avahi_browse_and_prefers_ipv4() {
        let output = "\
+;eth0;IPv4;NAS;_smb._tcp;local;nas.local;192.168.1.10;445;
=;eth0;IPv6;NAS;_smb._tcp;local;nas.local;fd00::10;445;\"\"
=;eth0;IPv4;Studio;_workstation._tcp;local;studio.local;192.168.1.20;139;\"\"
=;eth0;IPv4;Backup;_sftp-ssh._tcp;local;backup.local;192.168.1.30;2222;\"u=ali\"
=;eth0;IPv4;NAS;_smb._tcp;local;nas.local;192.168.1.10;445;\"\"
=;eth0;IPv4;Printer;_ipp._tcp;local;printer.local;192.168.1.40;631;\"\"
";
        let services = parse_avahi_browse(output);
        assert_eq!(services.len(), 3);
        assert_eq!(services[0].name, "Backup");
        assert_eq!(services[0].scheme, "sftp");
        assert_eq!(services[0].host, "backup.local");
        assert_eq!(services[0].address, "192.168.1.30");
        assert_eq!(services[0].port, 2222);
        assert_eq!(services[0].uri(), "sftp://192.168.1.30:2222/");

        assert_eq!(services[1].name, "NAS");
        assert_eq!(services[1].scheme, "smb");
        assert_eq!(services[1].address, "192.168.1.10", "IPv4 must win over IPv6");
        assert_eq!(services[1].port, 0, "default SMB port is omitted");
        assert_eq!(services[1].uri(), "smb://192.168.1.10/");

        assert_eq!(services[2].name, "Studio");
        assert_eq!(services[2].scheme, "smb");
        assert_eq!(services[2].port, 0, "workstation port 139 maps to default SMB");
    }

    #[test]
    fn dedupes_ipv6_after_ipv4_and_smb_workstation_duplicates() {
        let output = "\
=;eth0;IPv4;NAS;_smb._tcp;local;nas.local;192.168.1.10;445;
=;eth0;IPv6;NAS;_smb._tcp;local;nas.local;fd00::10;445;
=;eth0;IPv4;NAS;_workstation._tcp;local;nas.local;192.168.1.10;445;
=;eth0;IPv6;Studio;_smb._tcp;local;studio.local;fd00::20;445;
=;eth0;IPv4;Studio;_smb._tcp;local;studio.local;192.168.1.20;8445;
";
        let services = parse_avahi_browse(output);
        assert_eq!(services.len(), 2);
        let nas = services.iter().find(|s| s.name == "NAS").unwrap();
        assert_eq!(nas.address, "192.168.1.10");
        assert_eq!(nas.port, 0);
        let studio = services.iter().find(|s| s.name == "Studio").unwrap();
        assert_eq!(studio.address, "192.168.1.20");
        assert_eq!(studio.port, 8445);
    }

    #[test]
    fn parses_escaped_fields_and_ipv6_literals() {
        let output = "\
=;eth0;IPv4;My\\;NAS;_smb._tcp;local;my-nas.local;192.168.1.50;445;
=;eth0;IPv6;IPv6 Box;_sftp-ssh._tcp;local;box.local;fe80::1%eth0;22;
=;eth0;IPv4;Bad;_smb._tcp;local;bad.local;not-an-ip;445;
=;eth0;IPv4;NoPort;_smb._tcp;local;noport.local;192.168.1.60;0;
-;eth0;IPv4;Gone;_smb._tcp;local;gone.local;192.168.1.70;445;
";
        let services = parse_avahi_browse(output);
        assert_eq!(services.len(), 2);
        let escaped = services.iter().find(|s| s.name == "My;NAS").unwrap();
        assert_eq!(escaped.address, "192.168.1.50");
        let box6 = services
            .iter()
            .find(|s| s.name == "IPv6 Box")
            .unwrap();
        assert_eq!(box6.address, "fe80::1");
        assert_eq!(box6.port, 0);
        assert_eq!(box6.connection().uri(), "sftp://[fe80::1]/");
    }

    #[test]
    fn classifies_avahi_results_and_failures() {
        assert_eq!(
            classify_avahi_result(
                false,
                Some(127),
                "",
                "timeout: failed to run command 'avahi-browse': No such file or directory"
            ),
            LanState::Unavailable
        );
        assert_eq!(
            classify_avahi_result(false, Some(1), "", "Failed to create client object: Daemon not running"),
            LanState::Unavailable
        );
        assert_eq!(
            classify_avahi_result(false, Some(1), "", "avahi exploded"),
            LanState::Failed("avahi exploded".into())
        );
        assert!(matches!(
            classify_avahi_result(true, Some(0), "", ""),
            LanState::Ready(list) if list.is_empty()
        ));
        let state = classify_avahi_result(
            true,
            Some(0),
            "=;eth0;IPv4;NAS;_smb._tcp;local;nas.local;192.168.1.10;445;\n",
            "",
        );
        match state {
            LanState::Ready(list) => assert_eq!(list.len(), 1),
            other => panic!("expected ready state, got {other:?}"),
        }
    }
}
