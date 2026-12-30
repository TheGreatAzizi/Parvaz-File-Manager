// SPDX-License-Identifier: GPL-3.0-or-later
//! Removable devices, phones (MTP/PTP), network shares and disk partitions.
//!
//! Two sources are merged:
//!
//! * GIO's `VolumeMonitor` — mounted volumes and *unmounted* volumes. This is
//!   what exposes phones (gvfs-mtp / gvfs-gphoto2), USB sticks, external
//!   drives, optical media and network shares. Clicking an unmounted volume
//!   mounts it through GIO and navigates into the resulting mount point.
//! * UDisks2 (system D-Bus) — block devices with a filesystem that GIO's
//!   desktop-oriented volume monitor does not surface (for example internal
//!   partitions). They can be mounted/unmounted through UDisks2.
//!
//! A `VolumeMonitor` without `Volume` support was the reason phones and
//! un-auto-mounted flash drives never appeared in the sidebar before.

use crate::app::AppState;
use crate::i18n;
use crate::model::Location;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

/// A partition / filesystem block device reported by UDisks2.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockDevice {
    /// UDisks2 object path, e.g. `/org/freedesktop/UDisks2/block_devices/sdb1`.
    pub object_path: String,
    /// Kernel device node, e.g. `/dev/sdb1`.
    pub device: String,
    pub label: String,
    pub drive_model: String,
    pub fs_type: String,
    pub size: u64,
    pub mount_points: Vec<PathBuf>,
    pub removable: bool,
    pub ejectable: bool,
    pub hint_system: bool,
    /// UDisks2 Drive object path, used for Eject.
    pub drive_path: String,
    /// When this filesystem is the cleartext device of an unlocked encrypted
    /// volume, the object path of the `org.freedesktop.UDisks2.Encrypted`
    /// backing device (for example `/org/freedesktop/UDisks2/block_devices/sdb1`).
    pub crypto_backing: Option<String>,
}

/// A LUKS (or other) encrypted block device reported by UDisks2.
#[derive(Clone, Debug, PartialEq)]
pub struct EncryptedDevice {
    /// Object path of the encrypted block device itself.
    pub object_path: String,
    /// Kernel device node, e.g. `/dev/sdb1`.
    pub device: String,
    pub label: String,
    pub drive_model: String,
    pub drive_path: String,
    pub size: u64,
    /// Display hint such as `LUKS`, `LUKS2`, `BitLocker` or `TCRYPT`.
    pub hint_type: String,
    /// Object path of the cleartext device when unlocked; empty or `/` locked.
    pub cleartext_device: String,
    pub cleartext_node: Option<String>,
    pub cleartext_mount_points: Vec<PathBuf>,
    pub cleartext_fs_type: String,
    pub removable: bool,
    pub ejectable: bool,
    pub hint_system: bool,
}

impl EncryptedDevice {
    pub fn is_unlocked(&self) -> bool {
        !self.cleartext_device.is_empty() && self.cleartext_device != "/"
    }

    pub fn is_locked(&self) -> bool {
        !self.is_unlocked()
    }
}

/// Everything discovered from UDisks2 in one worker pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UDisksSnapshot {
    pub blocks: Vec<BlockDevice>,
    pub encrypted: Vec<EncryptedDevice>,
}

/// Link stored on the cleartext device of an unlocked encrypted volume so the
/// context menu can offer Lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptedRef {
    pub object_path: String,
    pub hint: String,
    pub cleartext_object: String,
}

/// Broad category used by the sidebar and the "This PC" overview to group
/// devices like a desktop file manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceClass {
    Internal,
    Removable,
    Optical,
    Phone,
    Camera,
    Network,
    Other,
}

impl DeviceClass {
    /// Display order of device sections in the "This PC" overview.
    pub fn section_order(self) -> u8 {
        match self {
            DeviceClass::Internal => 0,
            DeviceClass::Removable => 1,
            DeviceClass::Optical => 2,
            DeviceClass::Phone | DeviceClass::Camera => 3,
            DeviceClass::Network => 4,
            DeviceClass::Other => 5,
        }
    }

    /// Bilingual section heading key for this device category.
    pub fn section_key(self) -> &'static str {
        match self {
            DeviceClass::Internal => "drives",
            DeviceClass::Removable => "removable_devices",
            DeviceClass::Optical => "optical_drives",
            DeviceClass::Phone | DeviceClass::Camera => "phones_cameras",
            DeviceClass::Network => "network_locations",
            DeviceClass::Other => "other_devices",
        }
    }
}

/// Filesystem capacity and free-space numbers for a mounted location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskUsage {
    pub total: u64,
    pub used: u64,
    pub free: u64,
    /// Space available to unprivileged users (statvfs `f_bavail`).
    pub available: u64,
}

impl DiskUsage {
    /// Used capacity as a rounded percentage (0-100).
    pub fn used_percent(&self) -> u8 {
        if self.total == 0 {
            return 0;
        }
        let pct = (self.used as u128 * 100 + self.total as u128 / 2) / self.total as u128;
        pct.min(100) as u8
    }

    pub fn used_fraction(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.used as f64 / self.total as f64).clamp(0.0, 1.0)
        }
    }
}

/// Query capacity and free space for the filesystem containing `path`.
/// Returns `None` for pseudo filesystems, inaccessible paths and platforms
/// without a total-size attribute, so callers can hide the usage bar.
#[cfg(unix)]
pub fn disk_usage(path: &Path) -> Option<DiskUsage> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let unit = if st.f_frsize > 0 {
        st.f_frsize as u64
    } else {
        st.f_bsize as u64
    };
    let total = (st.f_blocks as u64).saturating_mul(unit);
    if total == 0 {
        return None;
    }
    let free = (st.f_bfree as u64).saturating_mul(unit).min(total);
    let available = (st.f_bavail as u64).saturating_mul(unit).min(total);
    Some(DiskUsage {
        total,
        used: total.saturating_sub(free),
        free,
        available,
    })
}

#[cfg(not(unix))]
pub fn disk_usage(path: &Path) -> Option<DiskUsage> {
    let file = gio::File::for_path(path);
    let info = file
        .query_filesystem_info(
            "filesystem::free,filesystem::size",
            None::<&gio::Cancellable>,
        )
        .ok()?;
    if !info.has_attribute("filesystem::free") || !info.has_attribute("filesystem::size") {
        return None;
    }
    let total = info.attribute_uint64("filesystem::size");
    if total == 0 {
        return None;
    }
    let free = info.attribute_uint64("filesystem::free").min(total);
    Some(DiskUsage {
        total,
        used: total.saturating_sub(free),
        free,
        available: free,
    })
}

#[derive(Clone)]
pub enum DeviceKind {
    /// Backed by GIO: an optional `Volume` (can be mounted) and/or a `Mount`
    /// (already mounted).
    Gio {
        volume: Option<gio::Volume>,
        mount: Option<gio::Mount>,
    },
    /// Backed by UDisks2.
    UDisks {
        object_path: String,
        drive_path: Option<String>,
    },
    /// A locked LUKS/encrypted volume backed by `org.freedesktop.UDisks2.Encrypted`.
    UDisksEncrypted {
        object_path: String,
        drive_path: Option<String>,
    },
    /// Found from the kernel (sysfs / mountinfo) when UDisks2 and GIO did not
    /// report it. `device` is the block device node, empty for phones.
    Kernel { device: String },
}

#[derive(Clone)]
pub struct Device {
    pub label: String,
    pub tooltip: String,
    pub icon: gio::Icon,
    /// Root of the current mount, when mounted.
    pub mount_path: Option<PathBuf>,
    /// Whether the user may safely unmount this device.
    pub can_unmount: bool,
    pub kind: DeviceKind,
    pub class: DeviceClass,
    /// Secondary line for cards: device node, filesystem or remote URI.
    pub detail: String,
    /// Capacity reported by UDisks2 or sysfs, when known.
    pub size_bytes: Option<u64>,
    /// Whether the underlying drive supports a safe hardware/media eject.
    pub can_eject: bool,
    /// Present when this is the cleartext filesystem of an unlocked encrypted
    /// volume; lets the menu lock the backing device again.
    pub encrypted: Option<EncryptedRef>,
}

impl Device {
    pub fn is_mounted(&self) -> bool {
        self.mount_path.is_some()
    }

    /// True for a locked LUKS/encrypted volume waiting for a passphrase.
    pub fn is_locked_encrypted(&self) -> bool {
        matches!(self.kind, DeviceKind::UDisksEncrypted { .. })
    }

    /// True for the cleartext filesystem of an unlocked encrypted volume.
    pub fn can_lock_encrypted(&self) -> bool {
        self.encrypted.is_some()
    }

    /// Capacity/free-space numbers for mounted local filesystems. Remote
    /// mounts and phones/cameras are skipped because their statfs values are
    /// either meaningless or can block while talking to the device.
    pub fn usage(&self) -> Option<DiskUsage> {
        if matches!(
            self.class,
            DeviceClass::Network | DeviceClass::Phone | DeviceClass::Camera
        ) {
            return None;
        }
        disk_usage(self.mount_path.as_deref()?)
    }

    /// Capacity for an unmounted drive/partition, when reported by UDisks2 or
    /// sysfs.
    pub fn unmounted_size(&self) -> Option<u64> {
        if self.is_mounted() {
            None
        } else {
            self.size_bytes
        }
    }
}

fn is_system_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s == "/"
        || s == "/home"
        || s == "/boot"
        || s.starts_with("/boot/")
        || s == "/usr"
        || s == "/var"
        || s == "/proc"
        || s == "/sys"
        || s == "/dev"
}

fn network_fs(fs: &str) -> bool {
    matches!(
        fs,
        "nfs" | "nfs4" | "cifs" | "smb3" | "smbfs" | "sshfs" | "davfs" | "afp" | "9p"
            | "ceph" | "glusterfs" | "fuse.sshfs" | "fuse.rclone" | "fuse.s3fs"
            | "fuse.curlftpfs" | "fuse.davfs"
    ) || fs.starts_with("fuse.sshfs")
}

fn mount_fs_type(path: &Path) -> Option<String> {
    parse_mountinfo(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
        .into_iter()
        .find(|m| m.mount_point == path)
        .map(|m| m.fs_type)
}

fn gvfs_component(path: &Path) -> Option<String> {
    let gvfs = glib::user_runtime_dir().join("gvfs");
    let rel = path.strip_prefix(&gvfs).ok()?;
    match rel.components().next()? {
        std::path::Component::Normal(s) => Some(s.to_string_lossy().to_string()),
        _ => None,
    }
}

fn decode_gvfs_value(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_gvfs_fields(rest: &str) -> HashMap<String, String> {
    rest.split(',')
        .filter_map(|part| {
            part.split_once('=').map(|(k, v)| {
                (k.to_string(), decode_gvfs_value(v))
            })
        })
        .collect()
}

fn gvfs_field<'a>(fields: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    fields.get(key).map(|s| s.as_str()).filter(|s| !s.is_empty())
}

fn encode_uri_part(s: &str) -> String {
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

fn encode_uri_path(path: &str) -> String {
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(encode_uri_part)
        .collect::<Vec<_>>()
        .join("/")
}

/// Turn a GVfs mount id into something friendlier for a subtitle and for
/// matching saved network connections. For example
/// `smb-share:server=nas,share=media` becomes `smb://nas/media`, and
/// `sftp:host=nas,user=ali` becomes `sftp://ali@nas/`. Components are
/// percent-encoded so the result is a valid URI that
/// `NetworkConnection::parse_uri` can parse back without ambiguity.
pub fn decode_gvfs_id(id: &str) -> String {
    if let Some(rest) = id.strip_prefix("smb-share:") {
        let fields = parse_gvfs_fields(rest);
        if let Some(server) = gvfs_field(&fields, "server") {
            let mut uri = String::from("smb://");
            if let Some(user) = gvfs_field(&fields, "user").or_else(|| gvfs_field(&fields, "username")) {
                if let Some(domain) = gvfs_field(&fields, "domain") {
                    uri.push_str(&encode_uri_part(domain));
                    uri.push(';');
                }
                uri.push_str(&encode_uri_part(user));
                uri.push('@');
            }
            uri.push_str(server);
            if let Some(share) = gvfs_field(&fields, "share") {
                uri.push('/');
                uri.push_str(&encode_uri_part(share));
            }
            return uri;
        }
    }
    for (prefix, scheme) in [
        ("sftp:", "sftp"),
        ("ftp:", "ftp"),
        ("dav:", "dav"),
        ("davs:", "davs"),
        ("nfs:", "nfs"),
        ("afp:", "afp"),
    ] {
        let Some(rest) = id.strip_prefix(prefix) else {
            continue;
        };
        let fields = parse_gvfs_fields(rest);
        let Some(host) = gvfs_field(&fields, "host") else {
            continue;
        };
        let mut uri = format!("{scheme}://");
        if let Some(user) = gvfs_field(&fields, "user").or_else(|| gvfs_field(&fields, "username")) {
            uri.push_str(&encode_uri_part(user));
            uri.push('@');
        }
        if host.contains(':') && !host.starts_with('[') {
            uri.push('[');
            uri.push_str(host);
            uri.push(']');
        } else {
            uri.push_str(host);
        }
        if let Some(port) = gvfs_field(&fields, "port") {
            uri.push(':');
            uri.push_str(port);
        }
        uri.push('/');
        if let Some(prefix_path) = gvfs_field(&fields, "prefix") {
            uri.push_str(&encode_uri_path(prefix_path));
        }
        return uri;
    }
    id.to_string()
}

fn classify_gio(
    volume: Option<&gio::Volume>,
    mount: Option<&gio::Mount>,
    path: Option<&Path>,
    unix_dev: Option<&str>,
) -> DeviceClass {
    if let Some(p) = path {
        if let Some(id) = gvfs_component(p) {
            if id.starts_with("mtp:") {
                return DeviceClass::Phone;
            }
            if id.starts_with("gphoto2:") {
                return DeviceClass::Camera;
            }
            return DeviceClass::Network;
        }
        if mount_fs_type(p).map(|fs| network_fs(&fs)).unwrap_or(false) {
            return DeviceClass::Network;
        }
    }
    if let Some(root) = volume.and_then(|v| v.activation_root()) {
        let uri = root.uri();
        match uri.split(':').next().unwrap_or("") {
            "mtp" => return DeviceClass::Phone,
            "gphoto2" => return DeviceClass::Camera,
            "smb" | "sftp" | "ftp" | "dav" | "davs" | "nfs" | "afp" | "network" => {
                return DeviceClass::Network;
            }
            _ => {}
        }
    }
    if let Some(v) = volume {
        if v.identifier("class")
            .map(|c| c.contains("network"))
            .unwrap_or(false)
        {
            return DeviceClass::Network;
        }
    }
    if let Some(dev) = unix_dev {
        if dev.starts_with("/dev/sr") {
            return DeviceClass::Optical;
        }
    }
    let drive_removable = volume
        .and_then(|v| v.drive())
        .map(|d| d.is_removable() || d.is_media_removable() || d.can_eject())
        .unwrap_or(false);
    if drive_removable || mount.map(|m| m.can_eject()).unwrap_or(false) {
        return DeviceClass::Removable;
    }
    if let Some(p) = path {
        if p.starts_with("/run/media") || p.starts_with("/media") {
            return DeviceClass::Removable;
        }
    }
    if unix_dev.is_some() {
        return DeviceClass::Internal;
    }
    DeviceClass::Other
}

fn gio_detail(
    volume: Option<&gio::Volume>,
    path: Option<&Path>,
    unix_dev: Option<&str>,
    class: DeviceClass,
) -> String {
    if let Some(dev) = unix_dev {
        return dev.to_string();
    }
    if matches!(class, DeviceClass::Phone | DeviceClass::Camera) {
        if let Some(p) = path {
            if let Some(id) = gvfs_component(p) {
                if id.starts_with("mtp:") {
                    return "MTP".to_string();
                }
                if id.starts_with("gphoto2:") {
                    return "PTP".to_string();
                }
            }
        }
        return if class == DeviceClass::Phone {
            "MTP".to_string()
        } else {
            "PTP".to_string()
        };
    }
    if let Some(root) = volume.and_then(|v| v.activation_root()) {
        let uri = root.uri().to_string();
        if !uri.is_empty() && !uri.starts_with("file:") {
            return uri;
        }
    }
    if class == DeviceClass::Network {
        if let Some(p) = path {
            if let Some(id) = gvfs_component(p) {
                return decode_gvfs_id(&id);
            }
        }
    }
    String::new()
}

/// Enumerate GIO mounts + volumes (must run on the main thread).
fn gio_devices(mounted_paths: &mut HashSet<PathBuf>, gio_unix_devices: &mut HashSet<String>) -> Vec<Device> {
    let monitor = gio::VolumeMonitor::get();
    let mut out: Vec<Device> = Vec::new();
    let mut seen_volume_ids: HashSet<String> = HashSet::new();

    // 1. Mounted volumes / shares / phones.
    for mount in monitor.mounts() {
        let Some(root) = mount.root().path() else {
            continue;
        };
        if root == Path::new("") || mounted_paths.contains(&root) {
            continue;
        }
        let volume = mount.volume();
        let unix_dev = volume
            .as_ref()
            .and_then(|v| v.identifier("unix-device"))
            .map(|s| s.to_string());
        if let Some(dev) = &unix_dev {
            gio_unix_devices.insert(dev.clone());
        }
        if let Some(v) = &volume {
            seen_volume_ids.insert(v.name().to_string());
        }
        // Prefer the volume's own name/icon: GVfs mount names are internal
        // ids such as "mtp" or "smb-share:server=..." while the volume carries
        // the user-facing device name ("Redmi 13", "USB Disk", ...).
        let label = volume
            .as_ref()
            .map(|v| v.name().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| mount.name().to_string());
        let icon = volume
            .as_ref()
            .map(|v| v.icon())
            .unwrap_or_else(|| mount.icon());
        let root_text = root.to_string_lossy().to_string();
        let mut tip = i18n::mounted_at(&root_text);
        if let Some(dev) = &unix_dev {
            tip.push_str(&format!("\n{}: {dev}", i18n::tr("device")));
        }
        mounted_paths.insert(root.clone());
        let can_unmount = !is_system_path(&root) && (mount.can_unmount() || volume.is_some());
        let can_eject = mount.can_eject()
            || volume
                .as_ref()
                .map(|v| {
                    v.can_eject()
                        || v.drive()
                            .map(|d| d.can_eject())
                            .unwrap_or(false)
                })
                .unwrap_or(false);
        let class = classify_gio(volume.as_ref(), Some(&mount), Some(&root), unix_dev.as_deref());
        let detail = gio_detail(volume.as_ref(), Some(&root), unix_dev.as_deref(), class);
        out.push(Device {
            label,
            tooltip: tip,
            icon,
            mount_path: Some(root),
            can_unmount,
            kind: DeviceKind::Gio {
                volume,
                mount: Some(mount),
            },
            class,
            detail,
            size_bytes: None,
            can_eject,
            encrypted: None,
        });
    }

    // 2. Unmounted GIO volumes: phones, USB sticks, external drives, shares.
    for volume in monitor.volumes() {
        // Skip volumes already represented by a mount we just listed.
        let mnt = volume.get_mount();
        if let Some(m) = &mnt {
            if let Some(root) = m.root().path() {
                if mounted_paths.contains(&root) {
                    continue;
                }
            }
        }
        let unix_dev = volume.identifier("unix-device").map(|s| s.to_string());
        if let Some(dev) = &unix_dev {
            gio_unix_devices.insert(dev.clone());
        }
        // Guard against duplicate volume objects.
        let dedupe = unix_dev
            .clone()
            .unwrap_or_else(|| format!("vol:{}", volume.name()));
        if !seen_volume_ids.insert(dedupe) {
            continue;
        }
        if !volume.can_mount() && mnt.is_none() {
            continue;
        }
        let name = volume.name().to_string();
        if name.is_empty() {
            continue;
        }
        let mount_path = mnt.as_ref().and_then(|m| m.root().path());
        if let Some(p) = &mount_path {
            if mounted_paths.contains(p) {
                continue;
            }
            mounted_paths.insert(p.clone());
        }
        let mut tip = if let Some(p) = &mount_path {
            i18n::mounted_at(&p.to_string_lossy())
        } else {
            i18n::tr("not_mounted").to_string()
        };
        if let Some(dev) = &unix_dev {
            tip.push_str(&format!("\n{}: {dev}", i18n::tr("device")));
        }
        let can_unmount = mount_path.as_ref().map(|p| !is_system_path(p)).unwrap_or(false);
        let can_eject = volume.can_eject()
            || volume
                .drive()
                .map(|d| d.can_eject())
                .unwrap_or(false);
        let class = classify_gio(Some(&volume), mnt.as_ref(), mount_path.as_deref(), unix_dev.as_deref());
        let detail = gio_detail(Some(&volume), mount_path.as_deref(), unix_dev.as_deref(), class);
        out.push(Device {
            label: name,
            tooltip: tip,
            icon: volume.icon(),
            mount_path,
            can_unmount,
            kind: DeviceKind::Gio {
                volume: Some(volume),
                mount: mnt,
            },
            class,
            detail,
            size_bytes: None,
            can_eject,
            encrypted: None,
        });
    }

    out
}

fn valid_drive_path(path: &str) -> bool {
    !path.is_empty() && path != "/"
}

fn block_to_device(block: &BlockDevice) -> Device {
    let mounted = block.mount_points.first().cloned();
    let optical = block.fs_type == "iso9660"
        || block.fs_type == "udf"
        || block.device.starts_with("/dev/sr");
    let class = if optical {
        DeviceClass::Optical
    } else if block.removable || block.ejectable {
        DeviceClass::Removable
    } else {
        DeviceClass::Internal
    };
    let icon_name = if optical {
        "media-optical-symbolic"
    } else if block.removable || block.ejectable {
        "drive-removable-media-symbolic"
    } else {
        "drive-harddisk-symbolic"
    };
    let mut tip = if let Some(p) = &mounted {
        i18n::mounted_at(&p.to_string_lossy())
    } else {
        i18n::tr("not_mounted").to_string()
    };
    tip.push_str(&format!("\n{}: {}", i18n::tr("device"), block.device));
    if !block.fs_type.is_empty() {
        tip.push_str(&format!(" ({})", block.fs_type));
    }
    if !block.drive_model.is_empty() {
        tip.push_str(&format!("\n{}", block.drive_model));
    }
    // System partitions (/, /boot, ...) must never be unmounted from here.
    let can_unmount = mounted.is_some() && !block.hint_system && !is_system_path(mounted.as_deref().unwrap_or(Path::new("/")));
    let detail = if block.fs_type.is_empty() {
        block.device.clone()
    } else {
        format!("{} · {}", block.device, block.fs_type)
    };
    Device {
        label: block.label.clone(),
        tooltip: tip,
        icon: gio::ThemedIcon::new(icon_name).upcast(),
        mount_path: mounted,
        can_unmount,
        kind: DeviceKind::UDisks {
            object_path: block.object_path.clone(),
            drive_path: valid_drive_path(&block.drive_path).then(|| block.drive_path.clone()),
        },
        class,
        detail,
        size_bytes: (block.size > 0).then_some(block.size),
        can_eject: block.ejectable && valid_drive_path(&block.drive_path),
        encrypted: None,
    }
}


// ---------------------------------------------------------------------------
// Kernel fallback: sysfs + mountinfo, used when UDisks2 / GVfs are missing
// ---------------------------------------------------------------------------

fn decode_mount_field(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 4], 8) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct MountEntry {
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub source: String,
}

/// Parse /proc/self/mountinfo.
pub fn parse_mountinfo(text: &str) -> Vec<MountEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else { continue };
        let l: Vec<&str> = left.split(' ').collect();
        let r: Vec<&str> = right.split(' ').collect();
        if l.len() < 5 || r.len() < 2 {
            continue;
        }
        out.push(MountEntry {
            mount_point: PathBuf::from(decode_mount_field(l[4])),
            fs_type: r[0].to_string(),
            source: decode_mount_field(r[1]),
        });
    }
    out
}

fn pseudo_fs(fs: &str) -> bool {
    matches!(
        fs,
        "proc" | "sysfs" | "devtmpfs" | "tmpfs" | "devpts" | "cgroup" | "cgroup2" | "overlay"
            | "squashfs" | "autofs" | "mqueue" | "hugetlbfs" | "debugfs" | "tracefs" | "securityfs"
            | "pstore" | "bpf" | "fusectl" | "configfs" | "efivarfs" | "ramfs" | "nsfs" | "binfmt_misc"
    ) || fs.starts_with("fuse.agent")
}

fn read_trim(path: &Path) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn label_for_device(dev: &str) -> Option<String> {
    let target = Path::new(dev).file_name()?.to_os_string();
    for dir in ["/dev/disk/by-label", "/dev/disk/by-uuid"] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            if let Ok(link) = std::fs::read_link(e.path()) {
                if link.file_name() == Some(target.as_os_str()) {
                    let name = e.file_name().to_string_lossy().to_string();
                    if dir.ends_with("by-label") {
                        return Some(decode_udev_name(&name));
                    }
                }
            }
        }
    }
    None
}

/// udev encodes special characters in by-label names as \\xNN.
fn decode_udev_name(name: &str) -> String {
    let b = name.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' {
            if let Ok(v) = u8::from_str_radix(&name[i + 2..i + 4], 16) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 { format!("{bytes} B") } else { format!("{v:.0} {}", UNITS[u]) }
}

/// Block devices and mounted phones discovered directly from the kernel.
fn kernel_devices(known_devices: &HashSet<String>, known_mounts: &HashSet<PathBuf>) -> Vec<Device> {
    let mut out = Vec::new();
    let mounts = parse_mountinfo(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
    let swaps = std::fs::read_to_string("/proc/swaps").unwrap_or_default();

    let mut names: Vec<String> = std::fs::read_dir("/sys/class/block")
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    names.sort();
    for name in names {
        if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("zram") || name.starts_with("dm-") {
            continue;
        }
        let sys = PathBuf::from("/sys/class/block").join(&name);
        let dev = format!("/dev/{name}");
        if known_devices.contains(&dev) {
            continue;
        }
        if swaps.lines().any(|l| l.split_whitespace().next() == Some(dev.as_str())) {
            continue;
        }
        let is_partition = sys.join("partition").exists();
        let optical = name.starts_with("sr");
        let parent_removable = if is_partition {
            sys.parent()
                .and_then(|_| std::fs::canonicalize(&sys).ok())
                .and_then(|p| p.parent().map(|d| read_trim(&d.join("removable")) == "1"))
                .unwrap_or(false)
        } else {
            read_trim(&sys.join("removable")) == "1"
        };
        let sectors: u64 = read_trim(&sys.join("size")).parse().unwrap_or(0);
        let dev_mounts: Vec<&MountEntry> = mounts
            .iter()
            .filter(|m| m.source == dev && !pseudo_fs(&m.fs_type))
            .collect();
        let home = glib::home_dir();
        let mounted_system = dev_mounts.iter().any(|m| {
            is_system_path(&m.mount_point)
                || m.mount_point == Path::new("/home")
                || home.starts_with(&m.mount_point)
        });
        if mounted_system {
            continue;
        }
        // Whole disks that are split into partitions are represented by the partitions.
        if !is_partition && !optical {
            let has_parts = std::fs::read_dir(&sys)
                .map(|rd| rd.flatten().any(|e| e.path().join("partition").exists()))
                .unwrap_or(false);
            if has_parts {
                continue;
            }
        }
        if optical && sectors == 0 {
            continue; // empty drive
        }
        let mount_path = dev_mounts
            .iter()
            .map(|m| m.mount_point.clone())
            .find(|p| !known_mounts.contains(p));
        if dev_mounts.iter().any(|m| known_mounts.contains(&m.mount_point)) {
            continue;
        }
        // Unmounted: only show partitions, removable media and optical discs,
        // so internal whole disks without a known filesystem stay hidden.
        if mount_path.is_none() && !(is_partition || parent_removable || optical) {
            continue;
        }
        if mount_path.is_none() && sectors == 0 {
            continue;
        }
        let model = {
            let base = std::fs::canonicalize(&sys).unwrap_or(sys.clone());
            let disk = if is_partition { base.parent().map(|p| p.to_path_buf()).unwrap_or(base) } else { base };
            let m = read_trim(&disk.join("device/model"));
            let v = read_trim(&disk.join("device/vendor"));
            let v = if v.starts_with("0x") { String::new() } else { v };
            let m = if m.starts_with("0x") { String::new() } else { m };
            format!("{v} {m}").trim().to_string()
        };
        let label = label_for_device(&dev).unwrap_or_else(|| {
            if !model.is_empty() {
                format!("{model} ({name})")
            } else {
                name.clone()
            }
        });
        let icon = if optical {
            "media-optical-symbolic"
        } else if parent_removable {
            "drive-removable-media-symbolic"
        } else {
            "drive-harddisk-symbolic"
        };
        let mut tip = match &mount_path {
            Some(p) => i18n::mounted_at(&p.to_string_lossy()),
            None => i18n::tr("not_mounted").to_string(),
        };
        tip.push_str(&format!("\n{}: {dev}", i18n::tr("device")));
        if sectors > 0 {
            tip.push_str(&format!(" ({})", human_size(sectors * 512)));
        }
        let can_unmount = mount_path.is_some();
        let class = if optical {
            DeviceClass::Optical
        } else if parent_removable {
            DeviceClass::Removable
        } else {
            DeviceClass::Internal
        };
        let fs_type = dev_mounts.first().map(|m| m.fs_type.clone()).unwrap_or_default();
        let detail = if fs_type.is_empty() {
            dev.clone()
        } else {
            format!("{dev} · {fs_type}")
        };
        out.push(Device {
            label,
            tooltip: tip,
            icon: gio::ThemedIcon::new(icon).upcast(),
            mount_path,
            can_unmount,
            kind: DeviceKind::Kernel { device: dev },
            class,
            detail,
            size_bytes: (sectors > 0).then_some(sectors.saturating_mul(512)),
            can_eject: false,
            encrypted: None,
        });
    }

    // Network filesystems mounted by the kernel (NFS, CIFS, sshfs, ...) that
    // GIO did not surface as volumes still belong in This PC's connections.
    let gvfs = glib::user_runtime_dir().join("gvfs");
    let mut seen_net: HashSet<PathBuf> = HashSet::new();
    for m in &mounts {
        if pseudo_fs(&m.fs_type) || !network_fs(&m.fs_type) {
            continue;
        }
        if known_mounts.contains(&m.mount_point)
            || seen_net.contains(&m.mount_point)
            || m.mount_point.starts_with(&gvfs)
            || out.iter().any(|d| d.mount_path.as_deref() == Some(m.mount_point.as_path()))
        {
            continue;
        }
        seen_net.insert(m.mount_point.clone());
        let label = m
            .mount_point
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| m.source.clone());
        let mut tip = i18n::mounted_at(&m.mount_point.to_string_lossy());
        if !m.source.is_empty() {
            tip.push_str(&format!("\n{}: {}", i18n::tr("device"), m.source));
        }
        let detail = if m.source.is_empty() {
            m.fs_type.clone()
        } else {
            format!("{} · {}", m.source, m.fs_type)
        };
        out.push(Device {
            label,
            tooltip: tip,
            icon: gio::ThemedIcon::new("folder-remote-symbolic").upcast(),
            mount_path: Some(m.mount_point.clone()),
            can_unmount: false,
            kind: DeviceKind::Kernel { device: String::new() },
            class: DeviceClass::Network,
            detail,
            size_bytes: None,
            can_eject: false,
            encrypted: None,
        });
    }

    // Phones / cameras exposed by GVfs under /run/user/<uid>/gvfs.
    if let Ok(rd) = std::fs::read_dir(&gvfs) {
        for e in rd.flatten() {
            let path = e.path();
            let fname = e.file_name().to_string_lossy().to_string();
            if known_mounts.contains(&path) {
                continue;
            }
            let (icon, fallback) = if fname.starts_with("mtp:") {
                ("phone-symbolic", i18n::tr("phone"))
            } else if fname.starts_with("gphoto2:") {
                ("camera-photo-symbolic", i18n::tr("camera"))
            } else {
                continue;
            };
            let label = fname
                .split_once("host=")
                .map(|(_, h)| h.trim_matches(['[', ']']).to_string())
                .filter(|h| !h.is_empty())
                .unwrap_or_else(|| fallback.to_string());
            let (class, detail) = if fname.starts_with("mtp:") {
                (DeviceClass::Phone, "MTP")
            } else {
                (DeviceClass::Camera, "PTP")
            };
            out.push(Device {
                label,
                tooltip: i18n::mounted_at(&path.to_string_lossy()),
                icon: gio::ThemedIcon::new(icon).upcast(),
                mount_path: Some(path),
                can_unmount: true,
                kind: DeviceKind::Kernel { device: String::new() },
                class,
                detail: detail.to_string(),
                size_bytes: None,
                can_eject: false,
                encrypted: None,
            });
        }
    }

    // USB phones/cameras that are connected but not mounted by GVfs.
    if let Ok(rd) = std::fs::read_dir("/sys/bus/usb/devices") {
        for e in rd.flatten() {
            let d = e.path();
            let product = read_trim(&d.join("product"));
            if product.is_empty() {
                continue;
            }
            let mut phone = false;
            if let Ok(ifs) = std::fs::read_dir(&d) {
                for i in ifs.flatten() {
                    let class = read_trim(&i.path().join("bInterfaceClass"));
                    let istr = read_trim(&i.path().join("interface")).to_lowercase();
                    if class.eq_ignore_ascii_case("06") || istr.contains("mtp") || istr.contains("ptp") {
                        phone = true;
                    }
                }
            }
            if !phone {
                continue;
            }
            if out.iter().any(|x| x.label.contains(&product)) || known_devices.contains(&product) {
                continue;
            }
            let bus = read_trim(&d.join("busnum"));
            let devnum = read_trim(&d.join("devnum"));
            let detail = if bus.is_empty() {
                "USB · MTP/PTP".to_string()
            } else {
                format!("USB {bus}:{devnum} · MTP/PTP")
            };
            out.push(Device {
                label: product,
                tooltip: i18n::tr("phone_not_mounted").to_string(),
                icon: gio::ThemedIcon::new("phone-symbolic").upcast(),
                mount_path: None,
                can_unmount: false,
                kind: DeviceKind::Kernel { device: format!("usb:{bus},{devnum}") },
                class: DeviceClass::Phone,
                detail,
                size_bytes: None,
                can_eject: false,
                encrypted: None,
            });
        }
    }
    out
}

/// Mount a kernel-discovered block device with udisksctl when available.
fn kernel_mount_block(app: &Rc<AppState>, dev: &Device, device: &str) {
    if glib::find_program_in_path("udisksctl").is_none() {
        app.toast(i18n::tr("mount_needs_udisks"));
        return;
    }
    app.toast(&i18n::mounting(&dev.label));
    let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
    let device = device.to_string();
    std::thread::spawn(move || {
        let res = std::process::Command::new("udisksctl")
            .args(["mount", "-b", &device, "--no-user-interaction"])
            .output()
            .map_err(|e| e.to_string())
            .and_then(|o| {
                if o.status.success() {
                    Ok(String::from_utf8_lossy(&o.stdout).to_string())
                } else {
                    Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
                }
            });
        let _ = tx.send(res);
    });
    let weak = Rc::downgrade(app);
    let label = dev.label.clone();
    glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
        let Some(app) = weak.upgrade() else { return glib::ControlFlow::Break };
        match rx.try_recv() {
            Ok(Ok(text)) => {
                app.sidebar.rebuild();
                app.toast(&i18n::device_mounted(&label));
                if let Some(mp) = text.rsplit(" at ").next() {
                    let mp = PathBuf::from(mp.trim().trim_end_matches('.'));
                    if mp.is_dir() {
                        app.navigate_active(Location::Local(mp));
                    }
                }
                glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                app.toast(&format!("{}: {e}", i18n::tr("mount_failed")));
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        }
    });
}

/// Mount a connected phone/camera through GVfs (MTP, then PTP).
fn kernel_mount_phone(app: &Rc<AppState>, dev: &Device, usb: &str) {
    let spec = usb.trim_start_matches("usb:");
    app.toast(&i18n::mounting(&dev.label));
    let uri = format!("mtp://[usb:{spec}]/");
    let file = gio::File::for_uri(&uri);
    let weak = Rc::downgrade(app);
    let label = dev.label.clone();
    let op = gtk::MountOperation::new(Some(&app.window));
    let uri2 = uri.clone();
    file.mount_enclosing_volume(
        gio::MountMountFlags::NONE,
        Some(&op),
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            match res {
                Ok(()) => {
                    app.sidebar.rebuild();
                    app.toast(&i18n::device_mounted(&label));
                    if let Some(p) = gio::File::for_uri(&uri2).path() {
                        app.navigate_active(Location::Local(p));
                    }
                }
                Err(e) => {
                    app.toast(&format!("{}: {}", i18n::tr("mount_failed"), plain_error(&e)));
                }
            }
        },
    );
}

fn kernel_unmount(app: &Rc<AppState>, path: &Path) {
    if glib::find_program_in_path("udisksctl").is_none() {
        // GVfs phone mounts can be unmounted through GIO.
        let mount = gio::File::for_path(path).find_enclosing_mount(None::<&gio::Cancellable>);
        if let Ok(m) = mount {
            let weak = Rc::downgrade(app);
            let root = path.to_path_buf();
            m.unmount_with_operation(
                gio::MountUnmountFlags::NONE,
                Some(&gtk::MountOperation::new(Some(&app.window))),
                None::<&gio::Cancellable>,
                move |res| {
                    if let Some(app) = weak.upgrade() {
                        app.sidebar.rebuild();
                        if res.is_ok() {
                            app.leave_unmounted_mount(&root);
                        }
                    }
                },
            );
            return;
        }
        app.toast(i18n::tr("mount_needs_udisks"));
        return;
    }
    let mp = path.to_path_buf();
    let _ = std::process::Command::new("udisksctl")
        .args(["unmount", "-b"])
        .arg(device_for_mount(&mp).unwrap_or_default())
        .status();
    app.sidebar.rebuild();
    app.leave_unmounted_mount(&mp);
}

fn device_for_mount(mp: &Path) -> Option<String> {
    parse_mountinfo(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
        .into_iter()
        .find(|m| m.mount_point == mp)
        .map(|m| m.source)
}

/// Combine GIO mounts/volumes with the latest UDisks2 block devices. Must be
/// called on the main thread.
pub fn list_devices(snapshot: &UDisksSnapshot) -> Vec<Device> {
    let blocks = snapshot.blocks.as_slice();
    let mut mounted_paths: HashSet<PathBuf> = HashSet::new();
    let mut gio_unix_devices: HashSet<String> = HashSet::new();
    let mut out = gio_devices(&mut mounted_paths, &mut gio_unix_devices);

    // Live mount points may also come from raw /proc mounts not (yet) reported
    // by GIO; use the block data itself to avoid duplicates either way.
    for block in blocks {
        if gio_unix_devices.contains(&block.device) {
            continue;
        }
        let mut dupe = false;
        for mp in &block.mount_points {
            if mounted_paths.contains(mp) {
                dupe = true;
                break;
            }
        }
        if dupe {
            continue;
        }
        for mp in &block.mount_points {
            mounted_paths.insert(mp.clone());
        }
        out.push(block_to_device(block));
    }
    // Attach UDisks2 capacity/filesystem details to GIO devices representing
    // the same block device or mounted filesystem; GIO's volume API does not
    // expose capacity, and GIO may surface an unmounted USB partition without
    // its filesystem type.
    for dev in &mut out {
        let b = blocks.iter().find(|b| {
            b.device == dev.detail
                || (dev.mount_path.is_some()
                    && b.mount_points.iter().any(|p| Some(p.as_path()) == dev.mount_path.as_deref()))
        });
        let Some(b) = b else { continue };
        if dev.size_bytes.is_none() && b.size > 0 {
            dev.size_bytes = Some(b.size);
        }
        if dev.detail.is_empty() || dev.detail == b.device {
            dev.detail = if b.fs_type.is_empty() {
                b.device.clone()
            } else {
                format!("{} · {}", b.device, b.fs_type)
            };
        }
        if b.fs_type == "iso9660" || b.fs_type == "udf" {
            dev.class = DeviceClass::Optical;
        } else if b.removable || b.ejectable {
            if matches!(dev.class, DeviceClass::Internal | DeviceClass::Other) {
                dev.class = DeviceClass::Removable;
            }
        }
    }
    let mut known_devices = gio_unix_devices.clone();
    for b in blocks {
        known_devices.insert(b.device.clone());
    }
    out.extend(kernel_devices(&known_devices, &mounted_paths));
    attach_encryption(&mut out, &snapshot.encrypted);
    out
}

fn device_matches_cleartext(dev: &Device, enc: &EncryptedDevice) -> bool {
    if let DeviceKind::UDisks { object_path, .. } = &dev.kind {
        if *object_path == enc.cleartext_device {
            return true;
        }
    }
    if let Some(mp) = dev.mount_path.as_deref() {
        if enc.cleartext_mount_points.iter().any(|p| p == mp) {
            return true;
        }
    }
    if let Some(node) = enc.cleartext_node.as_deref() {
        let first = dev.detail.split(" · ").next().unwrap_or("");
        if first == node {
            return true;
        }
    }
    false
}

fn encrypted_hint(enc: &EncryptedDevice) -> String {
    if enc.hint_type.is_empty() {
        i18n::tr("encrypted_volume").to_string()
    } else {
        enc.hint_type.clone()
    }
}

fn locked_encrypted_to_device(enc: &EncryptedDevice) -> Device {
    let hint = encrypted_hint(enc);
    let optical = enc.device.starts_with("/dev/sr");
    let class = if optical {
        DeviceClass::Optical
    } else if enc.removable || enc.ejectable {
        DeviceClass::Removable
    } else {
        DeviceClass::Internal
    };
    let mut tip = format!(
        "{}\n{}: {}",
        i18n::tr("locked_help"),
        i18n::tr("device"),
        enc.device
    );
    if !enc.drive_model.is_empty() {
        tip.push_str(&format!("\n{}", enc.drive_model));
    }
    let detail = format!("{} · {}", enc.device, hint);
    Device {
        label: format!("{} · {}", enc.label, i18n::locked_volume(&hint)),
        tooltip: tip,
        icon: gio::ThemedIcon::new("system-lock-screen-symbolic").upcast(),
        mount_path: None,
        can_unmount: false,
        kind: DeviceKind::UDisksEncrypted {
            object_path: enc.object_path.clone(),
            drive_path: valid_drive_path(&enc.drive_path).then(|| enc.drive_path.clone()),
        },
        class,
        detail,
        size_bytes: (enc.size > 0).then_some(enc.size),
        can_eject: enc.ejectable && valid_drive_path(&enc.drive_path),
        encrypted: None,
    }
}

/// Link encrypted cleartext filesystems to their backing Encrypted object and
/// add rows for locked encrypted volumes.
fn attach_encryption(devices: &mut Vec<Device>, encrypted: &[EncryptedDevice]) {
    for enc in encrypted {
        if enc.is_unlocked() {
            let hint = encrypted_hint(enc);
            for dev in devices.iter_mut() {
                if device_matches_cleartext(dev, enc) {
                    dev.encrypted = Some(EncryptedRef {
                        object_path: enc.object_path.clone(),
                        hint: hint.clone(),
                        cleartext_object: enc.cleartext_device.clone(),
                    });
                    break;
                }
            }
        } else if enc.is_locked()
            && !devices.iter().any(|d| {
                matches!(
                    &d.kind,
                    DeviceKind::UDisksEncrypted { object_path, .. } if *object_path == enc.object_path
                )
            })
        {
            devices.push(locked_encrypted_to_device(enc));
        }
    }
}

/// For a path inside a GVfs mount (`/run/user/<uid>/gvfs/<id>/...`) return
/// the mount root and a friendly name (volume name, else mount name).
/// Used to show "Redmi 13" instead of `mtp:host=...` in tabs and breadcrumbs.
pub fn gvfs_mount_info(path: &Path) -> Option<(PathBuf, String)> {
    let gvfs = glib::user_runtime_dir().join("gvfs");
    let rel = path.strip_prefix(&gvfs).ok()?;
    let mount_dir = match rel.components().next()? {
        std::path::Component::Normal(s) => s,
        _ => return None,
    };
    let root = gvfs.join(mount_dir);
    let monitor = gio::VolumeMonitor::get();
    for mount in monitor.mounts() {
        if mount.root().path().as_deref() == Some(root.as_path()) {
            let name = mount
                .volume()
                .map(|v| v.name().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| mount.name().to_string());
            return Some((root, name));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// UDisks2 discovery (runs on a worker thread)
// ---------------------------------------------------------------------------

fn variant_bytes(v: &glib::Variant) -> String {
    match v.fixed_array::<u8>() {
        Ok(bytes) => {
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..end]).to_string()
        }
        Err(_) => String::new(),
    }
}

fn variant_string(v: &glib::Variant) -> String {
    v.str().map(|s| s.to_string()).unwrap_or_default()
}

/// Look up `key` in an `a{sv}` dictionary and unwrap its variant value.
fn dict_get(dict: &glib::Variant, key: &str) -> Option<glib::Variant> {
    // Every child of a GVariant dictionary is a dict-entry `{kv}` whose own
    // children are the key and the value.
    for i in 0..dict.n_children() {
        let entry = dict.child_value(i);
        if entry.child_value(0).str() == Some(key) {
            // The value has type 'v'; FromVariant for Variant unwraps it.
            return entry.child_value(1).get::<glib::Variant>();
        }
    }
    None
}

fn dict_get_string(dict: &glib::Variant, key: &str) -> String {
    dict_get(dict, key)
        .map(|v| variant_string(&v))
        .unwrap_or_default()
}

fn dict_get_bytes(dict: &glib::Variant, key: &str) -> String {
    dict_get(dict, key)
        .map(|v| variant_bytes(&v))
        .unwrap_or_default()
}

fn dict_get_bool(dict: &glib::Variant, key: &str) -> bool {
    dict_get(dict, key)
        .and_then(|v| v.get::<bool>())
        .unwrap_or(false)
}

fn dict_get_u64(dict: &glib::Variant, key: &str) -> u64 {
    dict_get(dict, key)
        .and_then(|v| v.get::<u64>())
        .unwrap_or(0)
}

fn block_device_node(block: &glib::Variant) -> String {
    let dev = dict_get_bytes(block, "Device");
    if dev.is_empty() {
        dict_get_bytes(block, "PreferredDevice")
    } else {
        dev
    }
}

fn normalize_encryption_hint(encrypted_hint: &str, block_id_type: &str) -> String {
    let hint = encrypted_hint.trim();
    let lower = hint.to_ascii_lowercase();
    if lower.contains("luks2") {
        return "LUKS2".to_string();
    }
    if lower.contains("luks") {
        return "LUKS".to_string();
    }
    if lower.contains("bitlocker") {
        return "BitLocker".to_string();
    }
    if lower.contains("tcrypt") || lower.contains("truecrypt") || lower.contains("veracrypt") {
        return "TCRYPT".to_string();
    }
    if !hint.is_empty() {
        return hint.to_string();
    }
    let id = block_id_type.to_ascii_lowercase();
    if id.contains("luks2") {
        "LUKS2".to_string()
    } else if id.contains("luks") {
        "LUKS".to_string()
    } else if id.contains("bitlocker") {
        "BitLocker".to_string()
    } else if id.contains("tcrypt") || id.contains("truecrypt") || id.contains("veracrypt") {
        "TCRYPT".to_string()
    } else {
        String::new()
    }
}

/// Parse a `GetManagedObjects` reply into filesystem block devices and
/// encrypted (LUKS/BitLocker/…) volumes that are worth showing in the sidebar.
fn parse_managed_objects(reply: &glib::Variant) -> UDisksSnapshot {
    let objects = if reply.type_().as_str().starts_with('(') {
        reply.child_value(0)
    } else {
        reply.clone()
    };
    let n_obj = objects.n_children();

    // First pass: drives (for model names / removable flags).
    struct DriveInfo {
        model: String,
        removable: bool,
        ejectable: bool,
    }
    let mut drives: HashMap<String, DriveInfo> = HashMap::new();

    for i in 0..n_obj {
        let entry = objects.child_value(i);
        let Some(obj_path) = entry.child_value(0).str().map(|s| s.to_string()) else {
            continue;
        };
        let ifaces = entry.child_value(1);
        for j in 0..ifaces.n_children() {
            let ientry = ifaces.child_value(j);
            let name = ientry.child_value(0).str().unwrap_or("").to_string();
            let props = ientry.child_value(1);
            if name == "org.freedesktop.UDisks2.Drive" {
                let model = dict_get_string(&props, "Model");
                let vendor = dict_get_string(&props, "Vendor");
                let model = if model.is_empty() {
                    vendor
                } else if vendor.is_empty() || model.contains(&vendor) {
                    model
                } else {
                    format!("{vendor} {model}")
                };
                drives.insert(
                    obj_path.clone(),
                    DriveInfo {
                        model,
                        removable: dict_get_bool(&props, "Removable")
                            || dict_get_bool(&props, "MediaRemovable"),
                        ejectable: dict_get_bool(&props, "Ejectable"),
                    },
                );
            }
        }
    }

    // Second pass: collect Block / Filesystem / Encrypted interfaces.
    struct RawBlock {
        block: glib::Variant,
        fs: Option<glib::Variant>,
    }
    let mut raw_blocks: HashMap<String, RawBlock> = HashMap::new();
    let mut raw_encrypted: Vec<(String, glib::Variant)> = Vec::new();

    for i in 0..n_obj {
        let entry = objects.child_value(i);
        let Some(obj_path) = entry.child_value(0).str().map(|s| s.to_string()) else {
            continue;
        };
        if !obj_path.contains("/block_devices/") {
            continue;
        }
        let ifaces = entry.child_value(1);
        let mut block_props: Option<glib::Variant> = None;
        let mut fs_props: Option<glib::Variant> = None;
        let mut enc_props: Option<glib::Variant> = None;
        for j in 0..ifaces.n_children() {
            let ientry = ifaces.child_value(j);
            let name = ientry.child_value(0).str().unwrap_or("").to_string();
            let props = ientry.child_value(1);
            match name.as_str() {
                "org.freedesktop.UDisks2.Block" => block_props = Some(props),
                "org.freedesktop.UDisks2.Filesystem" => fs_props = Some(props),
                "org.freedesktop.UDisks2.Encrypted" => enc_props = Some(props),
                _ => {}
            }
        }
        if let Some(block) = block_props {
            raw_blocks.insert(
                obj_path.clone(),
                RawBlock {
                    block,
                    fs: fs_props,
                },
            );
        }
        if let Some(enc) = enc_props {
            raw_encrypted.push((obj_path, enc));
        }
    }

    // Third pass: filesystem block devices.
    let mut out: Vec<BlockDevice> = Vec::new();
    // object path -> (device node, mount points, fs type) for resolving the
    // cleartext device of an unlocked encrypted volume.
    let mut nodes: HashMap<String, (String, Vec<PathBuf>, String)> = HashMap::new();
    for (obj_path, raw) in &raw_blocks {
        let block = &raw.block;
        let device = block_device_node(block);
        let fs_type = dict_get_string(block, "IdType");
        let mut mount_points: Vec<PathBuf> = Vec::new();
        if let Some(fs) = &raw.fs {
            if let Some(mps) = dict_get(fs, "MountPoints") {
                // aay
                for k in 0..mps.n_children() {
                    let raw_mp = variant_bytes(&mps.child_value(k));
                    if !raw_mp.is_empty() {
                        mount_points.push(PathBuf::from(raw_mp));
                    }
                }
            }
        }
        nodes.insert(
            obj_path.clone(),
            (device.clone(), mount_points.clone(), fs_type.clone()),
        );

        let Some(fs) = &raw.fs else {
            continue;
        };
        let usage = dict_get_string(block, "IdUsage");
        if usage != "filesystem" || dict_get_bool(block, "HintIgnore") || device.is_empty() {
            continue;
        }
        let hint_system = dict_get_bool(block, "HintSystem");
        let fs_label = dict_get_string(block, "IdLabel");
        let fs_uuid = dict_get_string(block, "IdUUID");
        let drive_path = dict_get_string(block, "Drive");
        let drive = drives.get(&drive_path);
        let removable = drive.map(|d| d.removable || d.ejectable).unwrap_or(false);
        let ejectable = drive.map(|d| d.ejectable).unwrap_or(false);
        let drive_model = drive.map(|d| d.model.clone()).unwrap_or_default();
        let mut size = dict_get_u64(fs, "Size");
        if size == 0 {
            size = dict_get_u64(block, "Size");
        }
        let crypto_backing = {
            let s = dict_get_string(block, "CryptoBackingDevice");
            if s.is_empty() || s == "/" {
                None
            } else {
                Some(s)
            }
        };
        let short_dev = device.rsplit('/').next().unwrap_or(&device).to_string();
        let short_uuid: String = fs_uuid.chars().take(8).collect();
        let label = if !fs_label.is_empty() {
            fs_label
        } else if !drive_model.is_empty() {
            format!("{} ({short_dev})", drive_model)
        } else if !short_uuid.is_empty() {
            format!("{short_dev} · {short_uuid}")
        } else {
            short_dev
        };
        out.push(BlockDevice {
            object_path: obj_path.clone(),
            device,
            label,
            drive_model,
            fs_type,
            size,
            mount_points,
            removable,
            ejectable,
            hint_system,
            drive_path,
            crypto_backing,
        });
    }

    // Fourth pass: encrypted (LUKS/…) volumes.
    let mut encrypted: Vec<EncryptedDevice> = Vec::new();
    for (obj_path, enc) in raw_encrypted {
        let Some(raw) = raw_blocks.get(&obj_path) else {
            continue;
        };
        let block = &raw.block;
        if dict_get_bool(block, "HintIgnore") {
            continue;
        }
        let device = block_device_node(block);
        if device.is_empty() {
            continue;
        }
        let drive_path = dict_get_string(block, "Drive");
        let drive = drives.get(&drive_path);
        let removable = drive.map(|d| d.removable || d.ejectable).unwrap_or(false);
        let ejectable = drive.map(|d| d.ejectable).unwrap_or(false);
        let drive_model = drive.map(|d| d.model.clone()).unwrap_or_default();
        let id_label = dict_get_string(block, "IdLabel");
        let id_type = dict_get_string(block, "IdType");
        let short_dev = device.rsplit('/').next().unwrap_or(&device).to_string();
        let label = if !id_label.is_empty() {
            id_label
        } else if !drive_model.is_empty() {
            format!("{} ({short_dev})", drive_model)
        } else {
            short_dev
        };
        let hint_type = normalize_encryption_hint(
            &dict_get_string(&enc, "HintEncryptionType"),
            &id_type,
        );
        let mut cleartext_device = dict_get_string(&enc, "CleartextDevice");
        if cleartext_device == "/" {
            cleartext_device.clear();
        }
        let mut cleartext_node = None;
        let mut cleartext_mount_points = Vec::new();
        let mut cleartext_fs_type = String::new();
        if !cleartext_device.is_empty() {
            if let Some((node, mps, fs)) = nodes.get(&cleartext_device) {
                if !node.is_empty() {
                    cleartext_node = Some(node.clone());
                }
                cleartext_mount_points = mps.clone();
                cleartext_fs_type = fs.clone();
            }
        }
        let mut size = dict_get_u64(block, "Size");
        if size == 0 {
            if let Some((_, _, _)) = nodes.get(&cleartext_device) {
                // The backing block normally carries Size; fall back to the
                // cleartext filesystem if a synthetic reply omits it.
                if let Some(raw_fs) = raw_blocks
                    .get(&cleartext_device)
                    .and_then(|b| b.fs.as_ref())
                {
                    size = dict_get_u64(raw_fs, "Size");
                }
            }
        }
        encrypted.push(EncryptedDevice {
            object_path: obj_path,
            device,
            label,
            drive_model,
            drive_path,
            size,
            hint_type,
            cleartext_device,
            cleartext_node,
            cleartext_mount_points,
            cleartext_fs_type,
            removable,
            ejectable,
            hint_system: dict_get_bool(block, "HintSystem"),
        });
    }

    // Stable order: mounted first, then by device node.
    out.sort_by(|a, b| {
        let am = a.mount_points.is_empty();
        let bm = b.mount_points.is_empty();
        am.cmp(&bm).then_with(|| a.device.cmp(&b.device))
    });
    encrypted.sort_by(|a, b| a.device.cmp(&b.device));
    UDisksSnapshot {
        blocks: out,
        encrypted,
    }
}

/// Query UDisks2 on the system bus. Blocks on D-Bus; call from a worker thread.
pub fn fetch_udisks_snapshot() -> UDisksSnapshot {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>) else {
        return UDisksSnapshot::default();
    };
    let Ok(reply) = conn.call_sync(
        Some("org.freedesktop.UDisks2"),
        "/org/freedesktop/UDisks2",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        None,
        None,
        gio::DBusCallFlags::NONE,
        1200,
        None::<&gio::Cancellable>,
    ) else {
        return UDisksSnapshot::default();
    };
    parse_managed_objects(&reply)
}

/// Keep subscriptions (and the D-Bus connection they own) alive while
/// listening for UDisks2 change notifications.
pub fn watch_udisks(app: Weak<AppState>) -> Vec<gio::SignalSubscription> {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>) else {
        return Vec::new();
    };
    let mut subscriptions = Vec::new();
    for (iface, member, path) in [
        (
            "org.freedesktop.DBus.ObjectManager",
            "InterfacesAdded",
            Some("/org/freedesktop/UDisks2"),
        ),
        (
            "org.freedesktop.DBus.ObjectManager",
            "InterfacesRemoved",
            Some("/org/freedesktop/UDisks2"),
        ),
        // MountPoints lives on each block object (e.g. .../block_devices/sdb1),
        // so subscribe to PropertiesChanged on every UDisks2 path; the sender
        // filter still limits traffic to UDisks2 alone.
        (
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            None,
        ),
    ] {
        let weak = app.clone();
        subscriptions.push(conn.subscribe_to_signal(
            Some("org.freedesktop.UDisks2"),
            Some(iface),
            Some(member),
            path,
            None,
            gio::DBusSignalFlags::NONE,
            move |_| {
                if let Some(a) = weak.upgrade() {
                    crate::sidebar::Sidebar::schedule_rebuild(&a.sidebar);
                }
            },
        ));
    }
    subscriptions
}

/// Also subscribe to UDisks2 object-manager signals even if no connection was
/// available yet: nothing to do, the caller retries on the next rebuild.

// ---------------------------------------------------------------------------
// Mount / unmount / activate
// ---------------------------------------------------------------------------

pub fn plain_error(e: &glib::Error) -> String {
    let msg = e.message();
    // GDBus errors look like "GDBus.Error:org.freedesktop.UDisks2.Error.Failed: ...".
    // Strip only the D-Bus error name so the useful explanation (which may
    // itself contain ": ") stays intact.
    if let Some(rest) = msg.strip_prefix("GDBus.Error:") {
        if let Some((_, tail)) = rest.split_once(": ") {
            return tail.to_string();
        }
    }
    msg.to_string()
}

fn reply_string(reply: &glib::Variant) -> Option<String> {
    if let Some(s) = reply.str() {
        return Some(s.to_string());
    }
    if reply.n_children() == 0 {
        return None;
    }
    reply.child_value(0).str().map(|s| s.to_string())
}

/// Left click on a device row: open it when mounted, otherwise mount it first.
pub fn activate_device(app: &Rc<AppState>, dev: &Device) {
    if let Some(path) = &dev.mount_path {
        app.navigate_active(Location::Local(path.clone()));
        return;
    }
    mount_device(app, dev);
}

pub fn mount_device(app: &Rc<AppState>, dev: &Device) {
    if let Some(path) = &dev.mount_path {
        app.navigate_active(Location::Local(path.clone()));
        return;
    }
    match &dev.kind {
        DeviceKind::Gio { volume: Some(volume), .. } => {
            app.toast(&i18n::mounting(&dev.label));
            let weak = Rc::downgrade(app);
            let label = dev.label.clone();
            let volume2 = volume.clone();
            // GtkMountOperation shows password / question dialogs when a volume
            // needs credentials (SMB, LUKS, phones asking for confirmation...).
            let op = gtk::MountOperation::new(Some(&app.window));
            volume.mount(
                gio::MountMountFlags::NONE,
                Some(&op),
                None::<&gio::Cancellable>,
                move |res| {
                    let Some(app) = weak.upgrade() else { return };
                    match res {
                        Ok(()) => {
                            let path = volume2
                                .get_mount()
                                .and_then(|m| m.root().path())
                                .filter(|p| p.is_dir());
                            app.toast(&i18n::device_mounted(&label));
                            app.sidebar.rebuild();
                            if let Some(p) = path {
                                app.navigate_active(Location::Local(p));
                            }
                        }
                        Err(e) => {
                            app.toast(&format!("{}: {}", i18n::tr("mount_failed"), plain_error(&e)));
                            app.sidebar.rebuild();
                        }
                    }
                },
            );
        }
        DeviceKind::UDisks { object_path, .. } => {
            app.toast(&i18n::mounting(&dev.label));
            udisks_call(app, object_path, "Mount", &dev.label, true, None);
        }
        DeviceKind::UDisksEncrypted { object_path, .. } => {
            prompt_unlock(app, dev, object_path);
        }
        DeviceKind::Kernel { device } => {
            if device.starts_with("usb:") {
                kernel_mount_phone(app, dev, device);
            } else if !device.is_empty() {
                kernel_mount_block(app, dev, device);
            }
        }
        _ => {}
    }
}

pub fn unmount_device(app: &Rc<AppState>, dev: &Device) {
    if !dev.can_unmount {
        return;
    }
    app.toast(&i18n::unmounting(&dev.label));
    let mount_path = dev.mount_path.clone();
    match &dev.kind {
        DeviceKind::Gio { volume, mount } => {
            let weak = Rc::downgrade(app);
            let label = dev.label.clone();
            let mount_path = mount_path.clone();
            let op = gtk::MountOperation::new(Some(&app.window));
            let done = move |res: Result<(), glib::Error>| {
                let Some(app) = weak.upgrade() else { return };
                match res {
                    Ok(()) => {
                        app.sidebar.rebuild();
                        if let Some(root) = &mount_path {
                            app.leave_unmounted_mount(root);
                        }
                        app.toast(i18n::tr("unmounted_toast"));
                    }
                    Err(e) => {
                        let _ = &label;
                        app.toast(&format!("{}: {}", i18n::tr("unmount_failed"), plain_error(&e)));
                        app.sidebar.rebuild();
                    }
                }
            };
            if let Some(m) = mount {
                m.unmount_with_operation(
                    gio::MountUnmountFlags::NONE,
                    Some(&op),
                    None::<&gio::Cancellable>,
                    done,
                );
            } else if let Some(v) = volume {
                v.eject_with_operation(
                    gio::MountUnmountFlags::NONE,
                    Some(&op),
                    None::<&gio::Cancellable>,
                    done,
                );
            }
        }
        DeviceKind::UDisks { object_path, .. } => {
            udisks_call(app, object_path, "Unmount", &dev.label, false, mount_path);
        }
        DeviceKind::UDisksEncrypted { .. } => {}
        DeviceKind::Kernel { .. } => {
            if let Some(p) = &mount_path {
                kernel_unmount(app, p);
            }
        }
    }
}

/// Prompt for a LUKS passphrase and unlock the encrypted device.
fn prompt_unlock(app: &Rc<AppState>, dev: &Device, object_path: &str) {
    let weak = Rc::downgrade(app);
    let label = dev.label.clone();
    let object_path = object_path.to_string();
    let heading = i18n::tr("unlock_title");
    let body = i18n::unlock_prompt(&label);
    let ok_label = i18n::tr("unlock");
    crate::dialogs::prompt_passphrase(&app.window, heading, &body, ok_label, move |passphrase| {
        let Some(app) = weak.upgrade() else { return };
        unlock_device(&app, &object_path, &passphrase, &label);
    });
}

/// Call `org.freedesktop.UDisks2.Encrypted.Unlock(passphrase, options)`.
fn unlock_device(app: &Rc<AppState>, object_path: &str, passphrase: &str, label: &str) {
    app.toast(&i18n::unlocking(label));
    let weak = Rc::downgrade(app);
    let object_path = object_path.to_string();
    let label = label.to_string();
    let pass = passphrase.to_string();
    gio::bus_get(
        gio::BusType::System,
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            let conn = match res {
                Ok(c) => c,
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("unlocking_failed"),
                        plain_error(&e)
                    ));
                    return;
                }
            };
            let dict = HashMap::<String, glib::Variant>::new().to_variant();
            let pass_v = pass.to_variant();
            drop(pass);
            let params = glib::Variant::tuple_from_iter([&pass_v, &dict]);
            let weak2 = Rc::downgrade(&app);
            let label2 = label.clone();
            conn.call(
                Some("org.freedesktop.UDisks2"),
                &object_path,
                "org.freedesktop.UDisks2.Encrypted",
                "Unlock",
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                120_000,
                None::<&gio::Cancellable>,
                move |res| {
                    let Some(app) = weak2.upgrade() else { return };
                    match res {
                        Ok(reply) => {
                            app.sidebar.rebuild();
                            app.toast(&i18n::unlocked(&label2));
                            let Some(cleartext) = reply_string(&reply) else { return };
                            if !cleartext.starts_with("/org/freedesktop/UDisks2/block_devices/") {
                                return;
                            }
                            let weak3 = Rc::downgrade(&app);
                            glib::timeout_add_local_once(
                                std::time::Duration::from_millis(250),
                                move || {
                                    if let Some(app) = weak3.upgrade() {
                                        mount_after_unlock(&app, &cleartext);
                                    }
                                },
                            );
                        }
                        Err(e) => {
                            app.toast(&format!(
                                "{}: {}",
                                i18n::tr("unlocking_failed"),
                                plain_error(&e)
                            ));
                            app.sidebar.rebuild();
                        }
                    }
                },
            );
        },
    );
}

/// After a LUKS unlock, look up the mount path of the cleartext device once
/// the sidebar has refreshed its UDisks2/GIO snapshot and navigate to it.
fn schedule_navigate_to_unlocked_mount(app: &Rc<AppState>, object_path: &str) {
    let weak = Rc::downgrade(app);
    let object_path = object_path.to_string();
    glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
        let Some(app) = weak.upgrade() else { return };
        app.sidebar.rebuild();
        let path = app.sidebar.device_list().into_iter().find_map(|d| {
            let matches = matches!(
                &d.kind,
                DeviceKind::UDisks { object_path: p, .. } if *p == object_path
            ) || d
                .encrypted
                .as_ref()
                .map(|e| e.cleartext_object == object_path)
                .unwrap_or(false);
            matches.then_some(d.mount_path).flatten()
        });
        if let Some(path) = path {
            app.navigate_active(Location::Local(path));
        }
    });
}

/// Mount the freshly unlocked cleartext filesystem. If a volume monitor has
/// already auto-mounted it, navigate to that existing mount instead.
fn mount_after_unlock(app: &Rc<AppState>, object_path: &str) {
    let weak = Rc::downgrade(app);
    let object_path = object_path.to_string();
    gio::bus_get(
        gio::BusType::System,
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            let conn = match res {
                Ok(c) => c,
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("mount_failed"),
                        plain_error(&e)
                    ));
                    return;
                }
            };
            let dict = HashMap::<String, glib::Variant>::new().to_variant();
            let params = glib::Variant::tuple_from_iter([&dict]);
            let weak2 = Rc::downgrade(&app);
            let object_path2 = object_path.clone();
            conn.call(
                Some("org.freedesktop.UDisks2"),
                &object_path,
                "org.freedesktop.UDisks2.Filesystem",
                "Mount",
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                120_000,
                None::<&gio::Cancellable>,
                move |res| {
                    let Some(app) = weak2.upgrade() else { return };
                    match res {
                        Ok(reply) => {
                            app.sidebar.rebuild();
                            let path = reply_string(&reply)
                                .filter(|p| Path::new(p).is_dir())
                                .map(PathBuf::from);
                            if let Some(path) = path {
                                app.navigate_active(Location::Local(path));
                            } else {
                                schedule_navigate_to_unlocked_mount(&app, &object_path2);
                            }
                        }
                        Err(e) => {
                            let msg = plain_error(&e);
                            app.sidebar.rebuild();
                            if msg.to_ascii_lowercase().contains("already mounted") {
                                schedule_navigate_to_unlocked_mount(&app, &object_path2);
                            } else {
                                app.toast(&format!(
                                    "{}: {}",
                                    i18n::tr("mount_failed"),
                                    msg
                                ));
                            }
                        }
                    }
                },
            );
        },
    );
}

/// Lock the backing encrypted device again after the cleartext filesystem was
/// unmounted.
pub fn lock_device(app: &Rc<AppState>, dev: &Device) {
    let Some(enc) = dev.encrypted.clone() else { return };
    if dev.is_mounted() {
        app.toast(i18n::tr("unmount_before_lock"));
        return;
    }
    let label = dev.label.clone();
    app.toast(&i18n::locking(&label));
    let weak = Rc::downgrade(app);
    gio::bus_get(
        gio::BusType::System,
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            let conn = match res {
                Ok(c) => c,
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("locking_failed"),
                        plain_error(&e)
                    ));
                    return;
                }
            };
            let dict = HashMap::<String, glib::Variant>::new().to_variant();
            let params = glib::Variant::tuple_from_iter([&dict]);
            let weak2 = Rc::downgrade(&app);
            let label2 = label.clone();
            let enc_path = enc.object_path.clone();
            conn.call(
                Some("org.freedesktop.UDisks2"),
                &enc_path,
                "org.freedesktop.UDisks2.Encrypted",
                "Lock",
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                120_000,
                None::<&gio::Cancellable>,
                move |res| {
                    let Some(app) = weak2.upgrade() else { return };
                    match res {
                        Ok(_) => {
                            app.sidebar.rebuild();
                            app.toast(&i18n::locked_device(&label2));
                        }
                        Err(e) => {
                            app.toast(&format!(
                                "{}: {}",
                                i18n::tr("locking_failed"),
                                plain_error(&e)
                            ));
                            app.sidebar.rebuild();
                        }
                    }
                },
            );
        },
    );
}

/// Safely eject removable media (unmounting first when needed).
pub fn eject_device(app: &Rc<AppState>, dev: &Device) {
    if !dev.can_eject {
        return;
    }
    app.toast(i18n::tr("ejecting"));
    let mount_path = dev.mount_path.clone();
    match &dev.kind {
        DeviceKind::Gio { volume, mount } => {
            let weak = Rc::downgrade(app);
            let done = move |res: Result<(), glib::Error>| {
                let Some(app) = weak.upgrade() else { return };
                match res {
                    Ok(()) => {
                        if let Some(root) = &mount_path {
                            app.leave_unmounted_mount(root);
                        }
                        app.sidebar.rebuild();
                        app.toast(i18n::tr("ejected_toast"));
                    }
                    Err(e) => {
                        app.toast(&format!(
                            "{}: {}",
                            i18n::tr("eject_failed"),
                            plain_error(&e)
                        ));
                        app.sidebar.rebuild();
                    }
                }
            };
            let op = gtk::MountOperation::new(Some(&app.window));
            let mount_can_eject = mount.as_ref().map(|m| m.can_eject()).unwrap_or(false);
            if let Some(m) = mount.as_ref().filter(|_| mount_can_eject) {
                m.eject_with_operation(
                    gio::MountUnmountFlags::NONE,
                    Some(&op),
                    None::<&gio::Cancellable>,
                    done,
                );
            } else if let Some(v) = volume {
                v.eject_with_operation(
                    gio::MountUnmountFlags::NONE,
                    Some(&op),
                    None::<&gio::Cancellable>,
                    done,
                );
            } else if let Some(m) = mount {
                m.eject_with_operation(
                    gio::MountUnmountFlags::NONE,
                    Some(&op),
                    None::<&gio::Cancellable>,
                    done,
                );
            }
        }
        DeviceKind::UDisks {
            object_path,
            drive_path: Some(drive),
        } => {
            let label = dev.label.clone();
            if dev.is_mounted() {
                // Unmount first, then eject the drive/media.
                let weak = Rc::downgrade(app);
                let drive = drive.clone();
                let block_path = object_path.clone();
                let label2 = label.clone();
                let mount_path = mount_path.clone();
                gio::bus_get(
                    gio::BusType::System,
                    None::<&gio::Cancellable>,
                    move |res| {
                        let Some(app) = weak.upgrade() else { return };
                        let conn = match res {
                            Ok(c) => c,
                            Err(e) => {
                                app.toast(&format!(
                                    "{}: {}",
                                    i18n::tr("eject_failed"),
                                    plain_error(&e)
                                ));
                                return;
                            }
                        };
                        let dict = HashMap::<String, glib::Variant>::new().to_variant();
                        let params = glib::Variant::tuple_from_iter([&dict]);
                        let weak2 = Rc::downgrade(&app);
                        let drive2 = drive.clone();
                        let label3 = label2.clone();
                        let mount_path2 = mount_path.clone();
                        let block_path = block_path.clone();
                        conn.call(
                            Some("org.freedesktop.UDisks2"),
                            &block_path,
                            "org.freedesktop.UDisks2.Filesystem",
                            "Unmount",
                            Some(&params),
                            None,
                            gio::DBusCallFlags::NONE,
                            120_000,
                            None::<&gio::Cancellable>,
                            move |res| {
                                let Some(app) = weak2.upgrade() else { return };
                                match res {
                                    Ok(_) => {
                                        if let Some(root) = &mount_path2 {
                                            app.leave_unmounted_mount(root);
                                        }
                                        app.sidebar.rebuild();
                                        udisks_drive_eject(&app, &drive2, &label3);
                                    }
                                    Err(e) => {
                                        app.toast(&format!(
                                            "{}: {}",
                                            i18n::tr("eject_failed"),
                                            plain_error(&e)
                                        ));
                                        app.sidebar.rebuild();
                                    }
                                }
                            },
                        );
                    },
                );
            } else {
                udisks_drive_eject(app, drive, &label);
            }
        }
        DeviceKind::UDisksEncrypted {
            drive_path: Some(drive),
            ..
        } => {
            udisks_drive_eject(app, drive, &dev.label);
        }
        _ => {}
    }
}

fn udisks_drive_eject(app: &Rc<AppState>, drive_path: &str, label: &str) {
    let weak = Rc::downgrade(app);
    let drive_path = drive_path.to_string();
    let label = label.to_string();
    gio::bus_get(
        gio::BusType::System,
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            let conn = match res {
                Ok(c) => c,
                Err(e) => {
                    app.toast(&format!(
                        "{}: {}",
                        i18n::tr("eject_failed"),
                        plain_error(&e)
                    ));
                    return;
                }
            };
            let dict = HashMap::<String, glib::Variant>::new().to_variant();
            let params = glib::Variant::tuple_from_iter([&dict]);
            let weak2 = Rc::downgrade(&app);
            let label2 = label.clone();
            conn.call(
                Some("org.freedesktop.UDisks2"),
                &drive_path,
                "org.freedesktop.UDisks2.Drive",
                "Eject",
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                120_000,
                None::<&gio::Cancellable>,
                move |res| {
                    let Some(app) = weak2.upgrade() else { return };
                    match res {
                        Ok(_) => {
                            app.sidebar.rebuild();
                            app.toast(i18n::tr("ejected_toast"));
                        }
                        Err(e) => {
                            app.toast(&format!(
                                "{}: {}",
                                i18n::tr("eject_failed"),
                                plain_error(&e)
                            ));
                            app.sidebar.rebuild();
                        }
                    }
                    let _ = &label2;
                },
            );
        },
    );
}

/// Call `Mount`/`Unmount` on `org.freedesktop.UDisks2.Filesystem`.
fn udisks_call(
    app: &Rc<AppState>,
    object_path: &str,
    method: &str,
    label: &str,
    mounting: bool,
    mount_path: Option<PathBuf>,
) {
    let weak = Rc::downgrade(app);
    let object_path = object_path.to_string();
    let method = method.to_string();
    let label = label.to_string();
    gio::bus_get(
        gio::BusType::System,
        None::<&gio::Cancellable>,
        move |res| {
            let Some(app) = weak.upgrade() else { return };
            let conn = match res {
                Ok(c) => c,
                Err(e) => {
                    let key = if mounting { "mount_failed" } else { "unmount_failed" };
                    app.toast(&format!("{}: {}", i18n::tr(key), plain_error(&e)));
                    return;
                }
            };
            // Parameters: (a{sv}) — an empty option dictionary.
            let dict = HashMap::<String, glib::Variant>::new().to_variant();
            let params = glib::Variant::tuple_from_iter([&dict]);
            let weak2 = Rc::downgrade(&app);
            let label2 = label.clone();
            let mount_path = mount_path.clone();
            conn.call(
                Some("org.freedesktop.UDisks2"),
                &object_path,
                "org.freedesktop.UDisks2.Filesystem",
                &method,
                Some(&params),
                None,
                gio::DBusCallFlags::NONE,
                120_000,
                None::<&gio::Cancellable>,
                move |res| {
                    let Some(app) = weak2.upgrade() else { return };
                    match res {
                        Ok(reply) => {
                            app.sidebar.rebuild();
                            if mounting {
                                app.toast(&i18n::device_mounted(&label2));
                                if let Some(path) = reply_string(&reply) {
                                    if Path::new(&path).is_dir() {
                                        app.navigate_active(Location::Local(PathBuf::from(path)));
                                        return;
                                    }
                                }
                                // UDisks2 may report an empty mount point when
                                // it mounted according to fstab; refresh the
                                // device list and let the user click it.
                            } else {
                                if let Some(root) = &mount_path {
                                    app.leave_unmounted_mount(root);
                                }
                                app.toast(i18n::tr("unmounted_toast"));
                            }
                        }
                        Err(e) => {
                            let key = if mounting { "mount_failed" } else { "unmount_failed" };
                            app.toast(&format!("{}: {}", i18n::tr(key), plain_error(&e)));
                            app.sidebar.rebuild();
                        }
                    }
                },
            );
        },
    );
}

// ---------------------------------------------------------------------------
// Context menu for a device row in the sidebar
// ---------------------------------------------------------------------------

pub fn show_device_menu(
    widget: &impl IsA<gtk::Widget>,
    dev: &Device,
    app: &Weak<AppState>,
    x: f64,
    y: f64,
) {
    let menu = gio::Menu::new();
    if dev.is_locked_encrypted() {
        menu.append(Some(i18n::tr("unlock")), Some("dev.unlock"));
    } else if dev.is_mounted() {
        menu.append(Some(i18n::tr("open_device")), Some("dev.open"));
        if dev.can_unmount {
            menu.append(Some(i18n::tr("unmount")), Some("dev.unmount"));
        }
        if dev.can_lock_encrypted() && dev.can_unmount {
            menu.append(Some(i18n::tr("lock")), Some("dev.lock"));
        }
    } else {
        menu.append(Some(i18n::tr("mount")), Some("dev.mount"));
        if dev.can_lock_encrypted() {
            menu.append(Some(i18n::tr("lock")), Some("dev.lock"));
        }
    }
    if dev.can_eject {
        menu.append(Some(i18n::tr("eject")), Some("dev.eject"));
    }
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_has_arrow(false);
    popover.add_css_class("parvaz-context-menu");

    let group = gio::SimpleActionGroup::new();
    {
        let action = gio::SimpleAction::new("open", None);
        let weak = app.clone();
        let dev = dev.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                if let Some(p) = &dev.mount_path {
                    a.navigate_active(Location::Local(p.clone()));
                }
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("mount", None);
        let weak = app.clone();
        let dev = dev.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                mount_device(&a, &dev);
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("unmount", None);
        let weak = app.clone();
        let dev = dev.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                unmount_device(&a, &dev);
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("unlock", None);
        let weak = app.clone();
        let dev = dev.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                if let DeviceKind::UDisksEncrypted { object_path, .. } = &dev.kind {
                    prompt_unlock(&a, &dev, object_path);
                }
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("lock", None);
        let weak = app.clone();
        let dev = dev.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                lock_device(&a, &dev);
            }
        });
        group.add_action(&action);
    }
    {
        let action = gio::SimpleAction::new("eject", None);
        let weak = app.clone();
        let dev = dev.clone();
        action.connect_activate(move |_, _| {
            if let Some(a) = weak.upgrade() {
                eject_device(&a, &dev);
            }
        });
        group.add_action(&action);
    }
    popover.insert_action_group("dev", Some(&group));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_managed_objects_extracts_filesystems_and_skips_hints() {
        // Build a small synthetic GetManagedObjects reply:
        //  - sdb1: ext4 "USB Disk", mounted at /run/media/user/USB (removable drive)
        //  - sda2: ext4 "Data", not mounted (internal drive)
        //  - sda1: vfat, HintIgnore -> hidden (EFI)
        //  - sda3: swap (IdUsage=other) -> ignored
        let mut sdb1_block = HashMap::<String, glib::Variant>::new();
        sdb1_block.insert("Device".into(), vec![b'/', b'd', b'e', b'v', b'/', b's', b'd', b'b', b'1'].to_variant());
        sdb1_block.insert("IdUsage".into(), "filesystem".to_variant());
        sdb1_block.insert("IdType".into(), "ext4".to_variant());
        sdb1_block.insert("IdLabel".into(), "USB Disk".to_variant());
        sdb1_block.insert("Drive".into(), "/org/freedesktop/UDisks2/drives/USB".to_variant());
        let mut sdb1_fs = HashMap::<String, glib::Variant>::new();
        let mp: Vec<Vec<u8>> = vec![b"/run/media/user/USB".to_vec()];
        sdb1_fs.insert("MountPoints".into(), mp.to_variant());
        sdb1_fs.insert("Size".into(), 1234u64.to_variant());
        let mut sdb1_ifaces: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
        sdb1_ifaces.insert("org.freedesktop.UDisks2.Block".into(), sdb1_block);
        sdb1_ifaces.insert("org.freedesktop.UDisks2.Filesystem".into(), sdb1_fs);

        let mut sda2_block = HashMap::<String, glib::Variant>::new();
        sda2_block.insert("Device".into(), b"/dev/sda2".to_vec().to_variant());
        sda2_block.insert("IdUsage".into(), "filesystem".to_variant());
        sda2_block.insert("IdType".into(), "ext4".to_variant());
        sda2_block.insert("Drive".into(), "/org/freedesktop/UDisks2/drives/INT".to_variant());
        let mut sda2_fs = HashMap::<String, glib::Variant>::new();
        let no_mp: Vec<Vec<u8>> = Vec::new();
        sda2_fs.insert("MountPoints".into(), no_mp.to_variant());
        sda2_fs.insert("Size".into(), 999u64.to_variant());
        let mut sda2_ifaces: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
        sda2_ifaces.insert("org.freedesktop.UDisks2.Block".into(), sda2_block);
        sda2_ifaces.insert("org.freedesktop.UDisks2.Filesystem".into(), sda2_fs);

        let mut sda1_block = HashMap::<String, glib::Variant>::new();
        sda1_block.insert("Device".into(), b"/dev/sda1".to_vec().to_variant());
        sda1_block.insert("IdUsage".into(), "filesystem".to_variant());
        sda1_block.insert("HintIgnore".into(), true.to_variant());
        let mut sda1_ifaces: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
        sda1_ifaces.insert("org.freedesktop.UDisks2.Block".into(), sda1_block);
        sda1_ifaces.insert(
            "org.freedesktop.UDisks2.Filesystem".into(),
            HashMap::<String, glib::Variant>::new(),
        );

        let mut sda3_block = HashMap::<String, glib::Variant>::new();
        sda3_block.insert("Device".into(), b"/dev/sda3".to_vec().to_variant());
        sda3_block.insert("IdUsage".into(), "other".to_variant());
        let mut sda3_ifaces: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
        sda3_ifaces.insert("org.freedesktop.UDisks2.Block".into(), sda3_block);

        let mut usb_drive = HashMap::<String, glib::Variant>::new();
        usb_drive.insert("Model".into(), "Flash Drive".to_variant());
        usb_drive.insert("Removable".into(), true.to_variant());
        usb_drive.insert("Ejectable".into(), true.to_variant());
        let mut usb_ifaces: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
        usb_ifaces.insert("org.freedesktop.UDisks2.Drive".into(), usb_drive);

        let mut int_drive = HashMap::<String, glib::Variant>::new();
        int_drive.insert("Model".into(), "Internal SSD".to_variant());
        let mut int_ifaces: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
        int_ifaces.insert("org.freedesktop.UDisks2.Drive".into(), int_drive);

        let mut objects: HashMap<String, HashMap<String, HashMap<String, glib::Variant>>> =
            HashMap::new();
        objects.insert(format!("{}/block_devices/sdb1", "/org/freedesktop/UDisks2"), sdb1_ifaces);
        objects.insert(format!("{}/block_devices/sda2", "/org/freedesktop/UDisks2"), sda2_ifaces);
        objects.insert(format!("{}/block_devices/sda1", "/org/freedesktop/UDisks2"), sda1_ifaces);
        objects.insert(format!("{}/block_devices/sda3", "/org/freedesktop/UDisks2"), sda3_ifaces);
        objects.insert(format!("{}/drives/USB", "/org/freedesktop/UDisks2"), usb_ifaces);
        objects.insert(format!("{}/drives/INT", "/org/freedesktop/UDisks2"), int_ifaces);

        let reply = glib::Variant::tuple_from_iter([objects.to_variant()]);
        let snapshot = parse_managed_objects(&reply);
        let blocks = snapshot.blocks;
        assert_eq!(blocks.len(), 2);
        // Mounted first.
        assert_eq!(blocks[0].device, "/dev/sdb1");
        assert_eq!(blocks[0].label, "USB Disk");
        assert_eq!(blocks[0].fs_type, "ext4");
        assert_eq!(blocks[0].mount_points, vec![PathBuf::from("/run/media/user/USB")]);
        assert!(blocks[0].removable && blocks[0].ejectable);
        assert!(!blocks[0].hint_system);
        assert_eq!(blocks[0].size, 1234);
        // Unmounted internal partition gets the drive model in its label.
        assert_eq!(blocks[1].device, "/dev/sda2");
        assert_eq!(blocks[1].label, "Internal SSD (sda2)");
        assert!(blocks[1].mount_points.is_empty());
        assert!(!blocks[1].removable);
    }

    #[test]
    fn disk_usage_percent_rounding_and_clamping() {
        let half = DiskUsage { total: 200, used: 50, free: 150, available: 140 };
        assert_eq!(half.used_percent(), 25);
        assert!((half.used_fraction() - 0.25).abs() < f64::EPSILON);

        let rounding = DiskUsage { total: 3, used: 1, free: 2, available: 2 };
        assert_eq!(rounding.used_percent(), 33);
        let odd = DiskUsage { total: 200, used: 1, free: 199, available: 199 };
        assert_eq!(odd.used_percent(), 1);

        let empty = DiskUsage { total: 0, used: 0, free: 0, available: 0 };
        assert_eq!(empty.used_percent(), 0);
        assert_eq!(empty.used_fraction(), 0.0);

        let over = DiskUsage { total: 100, used: 150, free: 0, available: 0 };
        assert_eq!(over.used_percent(), 100);
        assert_eq!(over.used_fraction(), 1.0);
    }

    #[test]
    fn disk_usage_reads_a_real_filesystem() {
        let usage = disk_usage(&std::env::temp_dir()).expect("temp filesystem should report usage");
        assert!(usage.total > 0);
        assert!(usage.used <= usage.total);
        assert!(usage.available <= usage.total);
        assert!(usage.used_percent() <= 100);
    }

    #[test]
    fn network_and_gvfs_details() {
        assert!(network_fs("nfs4"));
        assert!(network_fs("fuse.sshfs"));
        assert!(!network_fs("ext4"));
        assert_eq!(
            decode_gvfs_id("smb-share:server=nas,share=media"),
            "smb://nas/media"
        );
        assert_eq!(decode_gvfs_id("mtp:host=phone"), "mtp:host=phone");
        assert_eq!(
            decode_gvfs_id("smb-share:server=nas,share=Media,user=ali,domain=CORP"),
            "smb://CORP;ali@nas/Media"
        );
        assert_eq!(
            decode_gvfs_id("sftp:host=nas,user=ali,port=2222,prefix=%2Fhome%2Fali"),
            "sftp://ali@nas:2222/home/ali"
        );
        assert_eq!(
            decode_gvfs_id(
                "smb-share:server=nas,share=My%20Share,user=a%40b,domain=My%20Domain"
            ),
            "smb://My%20Domain;a%40b@nas/My%20Share"
        );
        assert_eq!(
            decode_gvfs_id(
                "davs:host=cloud.example,ssl=true,user=ali,prefix=%2Fremote.php%2Fdav%2FMy%20Files"
            ),
            "davs://ali@cloud.example/remote.php/dav/My%20Files"
        );
    }

    #[test]
    fn udisks_dbus_signatures_and_reply_parsing_are_correct() {
        let dict = HashMap::<String, glib::Variant>::new().to_variant();
        let pass = "test-pass".to_variant();
        let unlock = glib::Variant::tuple_from_iter([&pass, &dict]);
        assert_eq!(unlock.type_().as_str(), "(sa{sv})");
        let no_args = glib::Variant::tuple_from_iter([&dict]);
        assert_eq!(no_args.type_().as_str(), "(a{sv})");

        let obj: glib::Variant = "/org/freedesktop/UDisks2/block_devices/dm_2d0"
            .to_variant();
        let tuple = glib::Variant::tuple_from_iter([&obj]);
        assert_eq!(
            reply_string(&tuple).as_deref(),
            Some("/org/freedesktop/UDisks2/block_devices/dm_2d0")
        );
        let mount_reply = glib::Variant::tuple_from_iter([&"/run/media/user/Vault".to_variant()]);
        assert_eq!(
            reply_string(&mount_reply).as_deref(),
            Some("/run/media/user/Vault")
        );
        let empty = glib::Variant::tuple_from_iter(std::iter::empty::<&glib::Variant>());
        assert_eq!(reply_string(&empty), None);
    }

    #[test]
    fn parses_locked_luks_and_creates_locked_device_row() {
        let mut block = HashMap::<String, glib::Variant>::new();
        block.insert("Device".into(), b"/dev/sdb1".to_vec().to_variant());
        block.insert("IdUsage".into(), "crypto".to_variant());
        block.insert("IdType".into(), "crypto_LUKS".to_variant());
        block.insert("Drive".into(), "/org/freedesktop/UDisks2/drives/USB".to_variant());
        block.insert("Size".into(), 4096u64.to_variant());
        let mut enc = HashMap::<String, glib::Variant>::new();
        enc.insert("CleartextDevice".into(), "/".to_variant());
        enc.insert("HintEncryptionType".into(), "".to_variant());
        let mut block_dev = HashMap::new();
        block_dev.insert("org.freedesktop.UDisks2.Block".to_string(), block);
        block_dev.insert("org.freedesktop.UDisks2.Encrypted".to_string(), enc);

        let mut drive = HashMap::<String, glib::Variant>::new();
        drive.insert("Model".into(), "USB Key".to_variant());
        drive.insert("Removable".into(), true.to_variant());
        drive.insert("Ejectable".into(), true.to_variant());
        let mut usb = HashMap::new();
        usb.insert("org.freedesktop.UDisks2.Drive".to_string(), drive);

        let mut objects: HashMap<String, HashMap<String, HashMap<String, glib::Variant>>> =
            HashMap::new();
        objects.insert("/org/freedesktop/UDisks2/block_devices/sdb1".into(), block_dev);
        objects.insert("/org/freedesktop/UDisks2/drives/USB".into(), usb);
        let reply = glib::Variant::tuple_from_iter([objects.to_variant()]);
        let snapshot = parse_managed_objects(&reply);
        assert!(snapshot.blocks.is_empty());
        assert_eq!(snapshot.encrypted.len(), 1);
        let e = &snapshot.encrypted[0];
        assert!(e.is_locked());
        assert_eq!(e.hint_type, "LUKS");
        assert_eq!(e.label, "USB Key (sdb1)");
        assert_eq!(e.drive_model, "USB Key");
        assert_eq!(e.size, 4096);
        assert!(e.removable && e.ejectable);
        assert_eq!(e.cleartext_device, "");

        let mut devices: Vec<Device> = Vec::new();
        attach_encryption(&mut devices, &snapshot.encrypted);
        assert_eq!(devices.len(), 1);
        let locked = &devices[0];
        assert!(locked.is_locked_encrypted());
        assert!(locked.encrypted.is_none());
        assert_eq!(locked.class, DeviceClass::Removable);
        assert!(locked.label.contains("LUKS"));
        assert!(locked.mount_path.is_none());
        assert!(locked.can_eject);
        assert_eq!(locked.unmounted_size(), Some(4096));
    }

    #[test]
    fn parses_unlocked_luks_and_links_cleartext_device_for_locking() {
        let mut backing_block = HashMap::<String, glib::Variant>::new();
        backing_block.insert("Device".into(), b"/dev/sdb2".to_vec().to_variant());
        backing_block.insert("IdUsage".into(), "crypto".to_variant());
        backing_block.insert("IdType".into(), "crypto_LUKS".to_variant());
        backing_block.insert("Drive".into(), "/org/freedesktop/UDisks2/drives/USB".to_variant());
        backing_block.insert("Size".into(), 8192u64.to_variant());
        let mut enc = HashMap::<String, glib::Variant>::new();
        enc.insert(
            "CleartextDevice".into(),
            "/org/freedesktop/UDisks2/block_devices/dm_2d0".to_variant(),
        );
        enc.insert("HintEncryptionType".into(), "LUKS2".to_variant());
        let mut backing_ifaces = HashMap::new();
        backing_ifaces.insert("org.freedesktop.UDisks2.Block".to_string(), backing_block);
        backing_ifaces.insert("org.freedesktop.UDisks2.Encrypted".to_string(), enc);

        let mut clear_block = HashMap::<String, glib::Variant>::new();
        clear_block.insert("Device".into(), b"/dev/dm-0".to_vec().to_variant());
        clear_block.insert("IdUsage".into(), "filesystem".to_variant());
        clear_block.insert("IdType".into(), "ext4".to_variant());
        clear_block.insert("IdLabel".into(), "Vault".to_variant());
        clear_block.insert("Drive".into(), "/org/freedesktop/UDisks2/drives/USB".to_variant());
        clear_block.insert(
            "CryptoBackingDevice".into(),
            "/org/freedesktop/UDisks2/block_devices/sdb2".to_variant(),
        );
        let mut clear_fs = HashMap::<String, glib::Variant>::new();
        let mps: Vec<Vec<u8>> = vec![b"/run/media/user/Vault".to_vec()];
        clear_fs.insert("MountPoints".into(), mps.to_variant());
        clear_fs.insert("Size".into(), 8192u64.to_variant());
        let mut clear_ifaces = HashMap::new();
        clear_ifaces.insert("org.freedesktop.UDisks2.Block".to_string(), clear_block);
        clear_ifaces.insert("org.freedesktop.UDisks2.Filesystem".to_string(), clear_fs);

        let mut drive = HashMap::<String, glib::Variant>::new();
        drive.insert("Model".into(), "USB Disk".to_variant());
        drive.insert("Removable".into(), true.to_variant());
        drive.insert("Ejectable".into(), true.to_variant());
        let mut usb = HashMap::new();
        usb.insert("org.freedesktop.UDisks2.Drive".to_string(), drive);

        let mut objects: HashMap<String, HashMap<String, HashMap<String, glib::Variant>>> =
            HashMap::new();
        objects.insert("/org/freedesktop/UDisks2/block_devices/sdb2".into(), backing_ifaces);
        objects.insert(
            "/org/freedesktop/UDisks2/block_devices/dm_2d0".into(),
            clear_ifaces,
        );
        objects.insert("/org/freedesktop/UDisks2/drives/USB".into(), usb);
        let reply = glib::Variant::tuple_from_iter([objects.to_variant()]);
        let snapshot = parse_managed_objects(&reply);
        assert_eq!(snapshot.blocks.len(), 1);
        assert_eq!(snapshot.blocks[0].device, "/dev/dm-0");
        assert_eq!(snapshot.blocks[0].crypto_backing.as_deref(), Some("/org/freedesktop/UDisks2/block_devices/sdb2"));
        assert_eq!(snapshot.encrypted.len(), 1);
        let e = &snapshot.encrypted[0];
        assert!(e.is_unlocked());
        assert_eq!(e.hint_type, "LUKS2");
        assert_eq!(e.cleartext_node.as_deref(), Some("/dev/dm-0"));
        assert_eq!(e.cleartext_mount_points, vec![PathBuf::from("/run/media/user/Vault")]);

        let mut devices = vec![Device {
            label: "Vault".into(),
            tooltip: String::new(),
            icon: gio::ThemedIcon::new("drive-removable-media-symbolic").upcast(),
            mount_path: Some(PathBuf::from("/run/media/user/Vault")),
            can_unmount: true,
            kind: DeviceKind::UDisks {
                object_path: "/org/freedesktop/UDisks2/block_devices/dm_2d0".into(),
                drive_path: Some("/org/freedesktop/UDisks2/drives/USB".into()),
            },
            class: DeviceClass::Removable,
            detail: "/dev/dm-0".into(),
            size_bytes: Some(8192),
            can_eject: true,
            encrypted: None,
        }];
        attach_encryption(&mut devices, &snapshot.encrypted);
        assert_eq!(devices.len(), 1, "unlocked volume must not add a second locked row");
        let enc_ref = devices[0]
            .encrypted
            .as_ref()
            .expect("cleartext device should know its backing encrypted volume");
        assert_eq!(enc_ref.object_path, "/org/freedesktop/UDisks2/block_devices/sdb2");
        assert_eq!(enc_ref.hint, "LUKS2");
        assert_eq!(
            enc_ref.cleartext_object,
            "/org/freedesktop/UDisks2/block_devices/dm_2d0"
        );
        assert!(devices[0].can_lock_encrypted());
        assert!(!devices[0].is_locked_encrypted());
    }

    /// Live check against the running host UDisks2 service. Not part of the
    /// default suite because headless CI or Windows may not have UDisks2.
    #[test]
    #[ignore = "requires a live UDisks2 system bus"]
    fn live_udisks_snapshot_parses_on_system_bus() {
        let snapshot = fetch_udisks_snapshot();
        assert!(
            !snapshot.blocks.is_empty(),
            "expected at least one filesystem on this machine's UDisks2 bus"
        );
        for block in &snapshot.blocks {
            assert!(
                block.device.starts_with("/dev/"),
                "unexpected device node: {:?}",
                block.device
            );
            assert!(!block.object_path.is_empty());
            assert!(!block.label.is_empty());
        }
        for enc in &snapshot.encrypted {
            assert!(enc.device.starts_with("/dev/"));
            assert!(enc.is_unlocked() || enc.is_locked());
            if enc.is_unlocked() {
                assert!(!enc.cleartext_device.is_empty());
            }
        }
    }

    #[test]
    fn normalizes_encryption_hints() {
        assert_eq!(normalize_encryption_hint("", "crypto_LUKS2"), "LUKS2");
        assert_eq!(normalize_encryption_hint("", "crypto_LUKS"), "LUKS");
        assert_eq!(normalize_encryption_hint("BitLocker", ""), "BitLocker");
        assert_eq!(normalize_encryption_hint("", "crypto_TCRYPT"), "TCRYPT");
        assert_eq!(normalize_encryption_hint("", ""), "");
    }

    #[test]
    fn device_class_sections_are_grouped_in_order() {
        assert!(DeviceClass::Internal.section_order() < DeviceClass::Removable.section_order());
        assert!(DeviceClass::Removable.section_order() < DeviceClass::Optical.section_order());
        assert!(DeviceClass::Optical.section_order() < DeviceClass::Phone.section_order());
        assert!(DeviceClass::Phone.section_order() < DeviceClass::Network.section_order());
        assert!(DeviceClass::Network.section_order() < DeviceClass::Other.section_order());
        assert_eq!(
            DeviceClass::Phone.section_key(),
            DeviceClass::Camera.section_key()
        );
        assert_eq!(DeviceClass::Internal.section_key(), "drives");
    }

    fn fake_device(class: DeviceClass, mount_path: Option<PathBuf>, size: Option<u64>) -> Device {
        Device {
            label: "Test".into(),
            tooltip: "Test".into(),
            icon: gio::ThemedIcon::new("drive-harddisk-symbolic").upcast(),
            mount_path,
            can_unmount: false,
            kind: DeviceKind::Kernel { device: String::new() },
            class,
            detail: String::new(),
            size_bytes: size,
            can_eject: false,
            encrypted: None,
        }
    }

    #[test]
    fn device_usage_skips_remote_and_portable_devices() {
        let tmp = std::env::temp_dir();
        assert!(fake_device(DeviceClass::Internal, Some(tmp.clone()), None).usage().is_some());
        assert!(fake_device(DeviceClass::Removable, Some(tmp.clone()), None).usage().is_some());
        for class in [DeviceClass::Network, DeviceClass::Phone, DeviceClass::Camera] {
            assert!(
                fake_device(class, Some(tmp.clone()), None).usage().is_none(),
                "{class:?} should not call statvfs"
            );
        }
        assert!(fake_device(DeviceClass::Internal, None, None).usage().is_none());
    }

    #[test]
    fn unmounted_size_only_applies_when_no_mount_path() {
        let unmounted = fake_device(DeviceClass::Removable, None, Some(64 * 1024 * 1024));
        assert_eq!(unmounted.unmounted_size(), Some(64 * 1024 * 1024));
        let mounted = fake_device(
            DeviceClass::Removable,
            Some(std::env::temp_dir()),
            Some(64 * 1024 * 1024),
        );
        assert_eq!(mounted.unmounted_size(), None);
    }
}
