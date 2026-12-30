// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared sidebar: pinned folders, places, Trash and devices/partitions.
//!
//! Devices combine GIO volumes/mounts (phones via MTP, USB sticks, external
//! drives, network shares) with UDisks2 block devices (partitions). Unmounted
//! volumes are listed too and are mounted on click.

use crate::app::AppState;
use crate::devices::{self, Device, UDisksSnapshot};
use crate::i18n;
use crate::model::{self, Location};
use crate::network::{self, LanService, LanState, NetworkConnection};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone)]
enum Target {
    Path(PathBuf),
    Trash,
    Computer,
    Device(Device),
    Network,
    Connection(NetworkConnection),
    LanService(LanService),
    ConnectServer,
}

struct ItemInfo {
    label: String,
    icon: gio::Icon,
    target: Target,
    tooltip: String,
    /// Small second line (free space / capacity / "not mounted").
    subtitle: Option<String>,
    /// Used fraction (0..=1) drawn as a thin usage bar under the caption.
    fraction: Option<f64>,
}

enum Entry {
    Heading(String),
    Separator,
    Item(ItemInfo),
}

pub struct Sidebar {
    pub widget: gtk::ScrolledWindow,
    list: gtk::ListBox,
    entries: RefCell<Vec<Entry>>,
    targets: RefCell<Vec<Option<Target>>>,
    bookmarks: RefCell<Vec<PathBuf>>,
    snapshot: RefCell<UDisksSnapshot>,
    connections: RefCell<Vec<NetworkConnection>>,
    /// Last completed (or in-progress) Avahi/DNS-SD discovery state.
    lan_state: RefCell<LanState>,
    lan_fetching: Cell<bool>,
    /// Last device list rendered, shared with the "This PC" overview so both
    /// views stay in sync without scanning sysfs/UDisks twice.
    device_list: RefCell<Vec<Device>>,
    block_fetching: Cell<bool>,
    block_loaded: Cell<bool>,
    rebuild_pending: Cell<bool>,
    syncing: Cell<bool>,
    app: Weak<AppState>,
    _monitor: gio::VolumeMonitor,
    _udisks: RefCell<Vec<gio::SignalSubscription>>,
}

impl Sidebar {
    pub fn new(app: Weak<AppState>, bookmarks: Vec<PathBuf>) -> Rc<Self> {
        let widget = gtk::ScrolledWindow::new();
        widget.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        widget.set_width_request(220);
        widget.set_vexpand(true);
        widget.set_hexpand(false);
        widget.add_css_class("parvaz-sidebar");

        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.add_css_class("navigation-sidebar");
        list.set_valign(gtk::Align::Start);
        widget.set_child(Some(&list));

        let monitor = gio::VolumeMonitor::get();

        let sidebar = Rc::new_cyclic(|weak_self: &Weak<Sidebar>| {
            let w = weak_self.clone();
            let app_for_rows = app.clone();
            list.connect_row_activated(move |list, row| {
                let Some(sb) = w.upgrade() else { return };
                if sb.syncing.get() {
                    return;
                }
                let idx = row.index() as usize;
                let target = sb.targets.borrow().get(idx).cloned().flatten();
                let Some(target) = target else { return };
                match target {
                    Target::Path(p) => {
                        if let Some(app) = app_for_rows.upgrade() {
                            app.navigate_active(Location::Local(p));
                        }
                    }
                    Target::Trash => {
                        if let Some(app) = app_for_rows.upgrade() {
                            app.navigate_active(Location::Trash);
                        }
                    }
                    Target::Computer => {
                        if let Some(app) = app_for_rows.upgrade() {
                            app.navigate_active(Location::Computer);
                        }
                    }
                    Target::Network => {
                        if let Some(app) = app_for_rows.upgrade() {
                            app.navigate_active(Location::Network);
                        }
                    }
                    Target::Device(dev) => {
                        if let Some(app) = app_for_rows.upgrade() {
                            devices::activate_device(&app, &dev);
                        }
                    }
                    Target::Connection(conn) => {
                        if let Some(app) = app_for_rows.upgrade() {
                            network::activate_connection(&app, &conn);
                        }
                    }
                    Target::LanService(svc) => {
                        if let Some(app) = app_for_rows.upgrade() {
                            network::activate_connection(&app, &svc.connection());
                        }
                    }
                    Target::ConnectServer => {
                        if let Some(app) = app_for_rows.upgrade() {
                            network::show_connect_dialog(&app, None);
                        }
                    }
                }
                let _ = list;
            });

            // GIO volume monitor: mounts, unmounted volumes (phones, USB
            // sticks, external drives), drives appearing/disappearing.
            macro_rules! watch {
                ($connect:ident) => {{
                    let app_m = app.clone();
                    monitor.$connect(move |_, _| {
                        if let Some(a) = app_m.upgrade() {
                            Sidebar::schedule_rebuild(&a.sidebar);
                        }
                    });
                }};
            }
            watch!(connect_mount_added);
            watch!(connect_mount_changed);
            watch!(connect_volume_added);
            watch!(connect_volume_removed);
            watch!(connect_volume_changed);
            watch!(connect_drive_connected);
            watch!(connect_drive_disconnected);
            watch!(connect_drive_changed);
            // A removed mount (unmount button, phone unplugged) must also pull
            // any tab still browsing inside it back to Home.
            {
                let app_m = app.clone();
                monitor.connect_mount_removed(move |_, mount| {
                    if let Some(a) = app_m.upgrade() {
                        if let Some(root) = mount.root().path() {
                            a.leave_unmounted_mount(&root);
                        }
                        Sidebar::schedule_rebuild(&a.sidebar);
                    }
                });
            }

            // UDisks2 object-manager signals (partitions added/removed/mounted).
            let udisks_conn = devices::watch_udisks(app.clone());

            Self {
                widget,
                list,
                entries: RefCell::new(Vec::new()),
                targets: RefCell::new(Vec::new()),
                bookmarks: RefCell::new(bookmarks),
                snapshot: RefCell::new(UDisksSnapshot::default()),
                connections: RefCell::new(network::load_connections()),
                lan_state: RefCell::new(LanState::Scanning),
                lan_fetching: Cell::new(false),
                device_list: RefCell::new(Vec::new()),
                block_fetching: Cell::new(false),
                block_loaded: Cell::new(false),
                rebuild_pending: Cell::new(false),
                syncing: Cell::new(false),
                app,
                _monitor: monitor,
                _udisks: RefCell::new(udisks_conn),
            }
        });
        sidebar.rebuild();
        sidebar.refresh_lan();
        sidebar
    }

    /// Replace the folders pinned to the sidebar and redraw the list.
    pub fn set_bookmarks(&self, bookmarks: Vec<PathBuf>) {
        *self.bookmarks.borrow_mut() = bookmarks;
        self.render();
    }

    /// Coalesce bursts of device signals into a single rebuild.
    pub fn schedule_rebuild(self: &Rc<Self>) {
        if self.rebuild_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(120), move || {
            if let Some(sb) = weak.upgrade() {
                sb.rebuild_pending.set(false);
                sb.rebuild();
            }
        });
    }

    /// Redraw from the current GIO state and refresh UDisks2 partitions in
    /// the background.
    pub fn rebuild(self: &Rc<Self>) {
        self.render();
        self.refresh_blocks();
    }

    fn refresh_blocks(self: &Rc<Self>) {
        if self.block_fetching.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        let (tx, rx) = mpsc::channel::<UDisksSnapshot>();
        std::thread::spawn(move || {
            let _ = tx.send(devices::fetch_udisks_snapshot());
        });
        // Never poll forever if the worker gets stuck on a dead system bus.
        let started = std::time::Instant::now();
        glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
            Ok(snapshot) => {
                if let Some(sb) = weak.upgrade() {
                    sb.block_fetching.set(false);
                    sb.block_loaded.set(true);
                    let changed = *sb.snapshot.borrow() != snapshot;
                    if changed {
                        *sb.snapshot.borrow_mut() = snapshot;
                        sb.render();
                    }
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => {
                if started.elapsed() > Duration::from_secs(8) {
                    if let Some(sb) = weak.upgrade() {
                        sb.block_fetching.set(false);
                    }
                    return glib::ControlFlow::Break;
                }
                if weak.upgrade().is_some() {
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(sb) = weak.upgrade() {
                    sb.block_fetching.set(false);
                }
                glib::ControlFlow::Break
            }
        });
    }

    /// Current LAN discovery state (cached, shared with overview/network page).
    pub fn lan_state(&self) -> LanState {
        self.lan_state.borrow().clone()
    }

    /// Rescan when opening the network page unless a non-empty result from a
    /// recent scan is already available (the page also has a Refresh button).
    pub fn ensure_lan_scanned(self: &Rc<Self>) {
        if self.lan_fetching.get() {
            return;
        }
        if let LanState::Ready(list) = &*self.lan_state.borrow() {
            if !list.is_empty() {
                return;
            }
        }
        self.refresh_lan();
    }

    /// Scan the local network for advertised SMB/SFTP/FTP/WebDAV services in
    /// the background. Coalesces repeated refresh requests while one is active.
    pub fn refresh_lan(self: &Rc<Self>) {
        if self.lan_fetching.replace(true) {
            return;
        }
        *self.lan_state.borrow_mut() = LanState::Scanning;
        self.render();
        let weak = Rc::downgrade(self);
        let (tx, rx) = mpsc::channel::<LanState>();
        std::thread::spawn(move || {
            let _ = tx.send(network::scan_lan());
        });
        let started = std::time::Instant::now();
        glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
            Ok(state) => {
                if let Some(sb) = weak.upgrade() {
                    sb.lan_fetching.set(false);
                    *sb.lan_state.borrow_mut() = state;
                    sb.render();
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => {
                // scan_lan() bounds avahi-browse itself; this is a final guard
                // against a stuck worker thread.
                if started.elapsed() > Duration::from_secs(10) {
                    if let Some(sb) = weak.upgrade() {
                        sb.lan_fetching.set(false);
                        *sb.lan_state.borrow_mut() =
                            LanState::Failed("network scan timed out".to_string());
                        sb.render();
                    }
                    return glib::ControlFlow::Break;
                }
                if weak.upgrade().is_some() {
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(sb) = weak.upgrade() {
                    sb.lan_fetching.set(false);
                    *sb.lan_state.borrow_mut() =
                        LanState::Failed("network scan worker stopped".to_string());
                    sb.render();
                }
                glib::ControlFlow::Break
            }
        });
    }

    fn place(label_key: &'static str, icon: &str, path: Option<PathBuf>) -> Option<Entry> {
        let path = path?;
        if !path.is_dir() {
            return None;
        }
        let tooltip = path.to_string_lossy().to_string();
        Some(Entry::Item(ItemInfo {
            label: i18n::tr(label_key).to_string(),
            icon: gio::ThemedIcon::new(icon).upcast(),
            target: Target::Path(path),
            tooltip,
            subtitle: None,
            fraction: None,
        }))
    }

    /// Redraw the ListBox from the cached state (no async work started).
    fn render(&self) {
        let mut entries: Vec<Entry> = Vec::new();

        // Folders pinned by the user (settings window / context menu).
        let pinned: Vec<PathBuf> = self
            .bookmarks
            .borrow()
            .iter()
            .filter(|p| p.is_dir())
            .cloned()
            .collect();
        if !pinned.is_empty() {
            entries.push(Entry::Heading(i18n::tr("pinned").to_string()));
            for path in pinned {
                let label = model::display_path(&path);
                let tooltip = path.to_string_lossy().to_string();
                entries.push(Entry::Item(ItemInfo {
                    label,
                    icon: gio::ThemedIcon::new("folder-symbolic").upcast(),
                    target: Target::Path(path),
                    tooltip,
                    subtitle: None,
                    fraction: None,
                }));
            }
        }

        entries.push(Entry::Heading(i18n::tr("places").to_string()));
        entries.push(Entry::Item(ItemInfo {
            label: i18n::tr("computer").to_string(),
            icon: gio::ThemedIcon::new("computer-symbolic").upcast(),
            target: Target::Computer,
            tooltip: i18n::tr("computer").to_string(),
            subtitle: None,
            fraction: None,
        }));
        let home = glib::home_dir();
        let special = |dir: glib::UserDirectory| glib::user_special_dir(dir);

        if let Some(e) = Self::place("home", "user-home-symbolic", Some(home)) {
            entries.push(e);
        }
        if let Some(e) = Self::place("desktop", "user-desktop-symbolic", special(glib::UserDirectory::Desktop)) {
            entries.push(e);
        }
        if let Some(e) = Self::place("documents", "folder-documents-symbolic", special(glib::UserDirectory::Documents)) {
            entries.push(e);
        }
        if let Some(e) = Self::place("downloads", "folder-download-symbolic", special(glib::UserDirectory::Downloads)) {
            entries.push(e);
        }
        if let Some(e) = Self::place("pictures", "folder-pictures-symbolic", special(glib::UserDirectory::Pictures)) {
            entries.push(e);
        }
        if let Some(e) = Self::place("music", "folder-music-symbolic", special(glib::UserDirectory::Music)) {
            entries.push(e);
        }
        if let Some(e) = Self::place("videos", "folder-videos-symbolic", special(glib::UserDirectory::Videos)) {
            entries.push(e);
        }
        entries.push(Entry::Item(ItemInfo {
            label: i18n::tr("trash").to_string(),
            icon: gio::ThemedIcon::new("user-trash-symbolic").upcast(),
            target: Target::Trash,
            tooltip: i18n::tr("trash").to_string(),
            subtitle: None,
            fraction: None,
        }));

        // Mounted + unmounted volumes/phones (GIO) and partitions (UDisks2).
        let devs = devices::list_devices(&self.snapshot.borrow());
        *self.device_list.borrow_mut() = devs.clone();
        if !devs.is_empty() {
            entries.push(Entry::Separator);
            entries.push(Entry::Heading(i18n::tr("devices").to_string()));
            for dev in &devs {
                let usage = dev.usage();
                let mut tooltip = dev.tooltip.clone();
                let subtitle = if let Some(u) = usage {
                    tooltip.push_str(&format!(
                        "\n{} · {}",
                        i18n::space_summary(
                            &model::format_size(u.available),
                            &model::format_size(u.total)
                        ),
                        i18n::used_percent(u.used_percent())
                    ));
                    Some(i18n::free_space(&model::format_size(u.available)))
                } else if let Some(size) = dev.unmounted_size() {
                    Some(format!(
                        "{} · {}",
                        model::format_size(size),
                        i18n::tr("not_mounted_short")
                    ))
                } else {
                    None
                };
                entries.push(Entry::Item(ItemInfo {
                    label: dev.label.clone(),
                    icon: dev.icon.clone(),
                    tooltip,
                    subtitle,
                    fraction: usage.map(|u| u.used_fraction()),
                    target: Target::Device(dev.clone()),
                }));
            }
        }

        // Network: local discovery page, one-shot connect action, saved
        // servers and services found on the LAN.
        let lan = self.lan_state.borrow().clone();
        entries.push(Entry::Separator);
        entries.push(Entry::Heading(i18n::tr("network").to_string()));
        entries.push(Entry::Item(ItemInfo {
            label: i18n::tr("local_network").to_string(),
            icon: gio::ThemedIcon::new("network-workgroup-symbolic").upcast(),
            target: Target::Network,
            tooltip: i18n::tr("local_network_subtitle").to_string(),
            subtitle: Some(lan.status_text()),
            fraction: None,
        }));
        entries.push(Entry::Item(ItemInfo {
            label: i18n::tr("connect_server").to_string(),
            icon: gio::ThemedIcon::new("network-server-symbolic").upcast(),
            target: Target::ConnectServer,
            tooltip: i18n::tr("proto_summary").to_string(),
            subtitle: None,
            fraction: None,
        }));
        for conn in self.connections.borrow().clone() {
            let connected = network::connected_path(&conn, &devs).is_some();
            let subtitle = i18n::tr(if connected {
                "connected_short"
            } else {
                "not_connected_short"
            })
            .to_string();
            let mut tooltip = conn.tooltip();
            tooltip.push_str("\n");
            tooltip.push_str(&subtitle);
            entries.push(Entry::Item(ItemInfo {
                label: conn.display_label(),
                icon: gio::ThemedIcon::new(if conn.scheme == "smb" {
                    "folder-remote-symbolic"
                } else {
                    "network-server-symbolic"
                })
                .upcast(),
                target: Target::Connection(conn),
                tooltip,
                subtitle: Some(subtitle),
                fraction: None,
            }));
        }
        if let LanState::Ready(services) = &lan {
            for svc in services {
                let connected = network::connected_path(&svc.connection(), &devs).is_some();
                let subtitle = if connected {
                    format!(
                        "{} · {}",
                        svc.protocol_label(),
                        i18n::tr("connected_short")
                    )
                } else {
                    format!("{} · {}", svc.protocol_label(), svc.host_label())
                };
                let mut tooltip = svc.tooltip();
                tooltip.push('\n');
                tooltip.push_str(&subtitle);
                entries.push(Entry::Item(ItemInfo {
                    label: svc.name.clone(),
                    icon: gio::ThemedIcon::new(svc.icon_name()).upcast(),
                    target: Target::LanService(svc.clone()),
                    tooltip,
                    subtitle: Some(subtitle),
                    fraction: None,
                }));
            }
        }

        // Rebuild the ListBox.
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let mut targets: Vec<Option<Target>> = Vec::new();
        for entry in &entries {
            let row = gtk::ListBoxRow::new();
            match entry {
                Entry::Heading(text) => {
                    row.add_css_class("parvaz-sidebar-heading");
                    row.set_activatable(false);
                    row.set_selectable(false);
                    row.set_focusable(false);
                    let label = gtk::Label::new(Some(text));
                    label.set_xalign(0.0);
                    label.add_css_class("heading");
                    label.add_css_class("dim-label");
                    label.set_margin_top(12);
                    label.set_margin_bottom(4);
                    label.set_margin_start(10);
                    label.set_margin_end(10);
                    row.set_child(Some(&label));
                    targets.push(None);
                }
                Entry::Separator => {
                    row.add_css_class("parvaz-sidebar-separator");
                    row.set_activatable(false);
                    row.set_selectable(false);
                    row.set_focusable(false);
                    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
                    sep.set_margin_top(8);
                    sep.set_margin_bottom(8);
                    sep.set_margin_start(10);
                    sep.set_margin_end(10);
                    row.set_child(Some(&sep));
                    targets.push(None);
                }
                Entry::Item(info) => {
                    row.add_css_class("parvaz-sidebar-item");
                    row.set_activatable(true);
                    row.set_selectable(true);
                    let bx = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    bx.set_margin_top(5);
                    bx.set_margin_bottom(5);
                    bx.set_margin_start(9);
                    bx.set_margin_end(9);
                    let image = gtk::Image::from_gicon(&info.icon);
                    image.set_pixel_size(16);
                    image.set_valign(gtk::Align::Center);
                    let text_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
                    text_box.set_hexpand(true);
                    text_box.set_valign(gtk::Align::Center);
                    let label = gtk::Label::new(Some(&info.label));
                    label.set_xalign(0.0);
                    label.set_hexpand(true);
                    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    text_box.append(&label);
                    if let Some(subtitle) = &info.subtitle {
                        let sub = gtk::Label::new(Some(subtitle));
                        sub.set_xalign(0.0);
                        sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
                        sub.add_css_class("parvaz-sidebar-caption");
                        text_box.append(&sub);
                    }
                    if let Some(fraction) = info.fraction {
                        let bar = gtk::ProgressBar::new();
                        bar.set_fraction(fraction.clamp(0.0, 1.0));
                        bar.set_halign(gtk::Align::Fill);
                        bar.set_valign(gtk::Align::Center);
                        bar.add_css_class("parvaz-usage-bar");
                        bar.add_css_class("parvaz-sidebar-usage");
                        text_box.append(&bar);
                    }
                    bx.append(&image);
                    bx.append(&text_box);
                    row.set_child(Some(&bx));
                    row.set_tooltip_text(Some(&info.tooltip));

                    if let Target::Device(dev) = &info.target {
                        row.add_css_class("parvaz-sidebar-device");
                        if dev.is_mounted() {
                            row.add_css_class("parvaz-device-mounted");
                        } else {
                            row.add_css_class("parvaz-device-unmounted");
                        }
                        // Right click: open / mount / unmount.
                        let gesture = gtk::GestureClick::new();
                        gesture.set_button(gdk::BUTTON_SECONDARY);
                        let app_w = self.app.clone();
                        let dev_c = dev.clone();
                        let row_c = row.clone();
                        gesture.connect_pressed(move |_, _n, x, y| {
                            devices::show_device_menu(&row_c, &dev_c, &app_w, x, y);
                        });
                        row.add_controller(gesture);
                    }
                    if let Target::Connection(conn) = &info.target {
                        row.add_css_class("parvaz-sidebar-connection");
                        let gesture = gtk::GestureClick::new();
                        gesture.set_button(gdk::BUTTON_SECONDARY);
                        let app_w = self.app.clone();
                        let conn_c = conn.clone();
                        let row_c = row.clone();
                        gesture.connect_pressed(move |_, _n, x, y| {
                            network::show_connection_menu(&row_c, &conn_c, &app_w, x, y);
                        });
                        row.add_controller(gesture);
                    }
                    if matches!(info.target, Target::Network) {
                        row.add_css_class("parvaz-sidebar-network");
                    }
                    if matches!(info.target, Target::LanService(_)) {
                        row.add_css_class("parvaz-sidebar-lan-service");
                    }
                    targets.push(Some(info.target.clone()));
                }
            }
            self.list.append(&row);
        }

        *self.entries.borrow_mut() = entries;
        *self.targets.borrow_mut() = targets;

        if let Some(app) = self.app.upgrade() {
            if let Some(browser) = app.active_browser() {
                let loc = browser.current_location();
                self.sync(&loc);
            }
            app.refresh_overviews();
        }
    }

    pub fn sync(&self, location: &Location) {
        self.syncing.set(true);
        let targets = self.targets.borrow();
        let mut selected = false;
        for (idx, target) in targets.iter().enumerate() {
            let matches = match (target, location) {
                (Some(Target::Path(p)), Location::Local(loc)) => p == loc,
                (Some(Target::Device(dev)), Location::Local(loc)) => {
                    dev.mount_path.as_deref() == Some(loc.as_path())
                }
                (Some(Target::Connection(conn)), Location::Local(loc)) => {
                    network::location_in_connection(conn, loc)
                        || network::connected_path(conn, &self.device_list.borrow())
                            .map(|p| loc == &p)
                            .unwrap_or(false)
                }
                (Some(Target::LanService(svc)), Location::Local(loc)) => {
                    network::location_in_connection(&svc.connection(), loc)
                }
                (Some(Target::Trash), Location::Trash) => true,
                (Some(Target::Computer), Location::Computer) => true,
                (Some(Target::Network), Location::Network) => true,
                _ => false,
            };
            if matches {
                if let Some(row) = self.list.row_at_index(idx as i32) {
                    self.list.select_row(Some(&row));
                    selected = true;
                }
                break;
            }
        }
        if !selected {
            self.list.unselect_all();
        }
        drop(targets);
        self.syncing.set(false);
    }

    /// Saved network connections shown in the sidebar and overview.
    pub fn connections(&self) -> Vec<NetworkConnection> {
        self.connections.borrow().clone()
    }

    /// Add a saved connection, or replace `old` when editing, and persist it.
    pub fn upsert_connection(&self, conn: NetworkConnection, old: Option<&NetworkConnection>) {
        let mut list = self.connections.borrow().clone();
        if let Some(old) = old {
            if let Some(pos) = list.iter().position(|c| c == old) {
                list[pos] = conn;
            } else if !list.iter().any(|c| c == &conn) {
                list.push(conn);
            }
        } else if !list.iter().any(|c| c == &conn) {
            list.push(conn);
        }
        let mut deduped: Vec<NetworkConnection> = Vec::with_capacity(list.len());
        for c in &list {
            if !deduped.contains(c) {
                deduped.push(c.clone());
            }
        }
        match network::save_connections(&deduped) {
            Ok(()) => {
                *self.connections.borrow_mut() = deduped;
                self.render();
            }
            Err(e) => {
                if let Some(app) = self.app.upgrade() {
                    app.toast(&format!("{}: {}", i18n::tr("save_failed"), e));
                }
            }
        }
    }

    /// Remove a saved connection and persist the change.
    pub fn remove_connection(&self, conn: &NetworkConnection) {
        let mut list = self.connections.borrow().clone();
        list.retain(|c| c != conn);
        match network::save_connections(&list) {
            Ok(()) => {
                *self.connections.borrow_mut() = list;
                self.render();
            }
            Err(e) => {
                if let Some(app) = self.app.upgrade() {
                    app.toast(&format!("{}: {}", i18n::tr("save_failed"), e));
                }
            }
        }
    }

    /// Snapshot of the merged GIO/UDisks2/kernel device list used by the
    /// "This PC" overview.
    pub fn device_list(&self) -> Vec<Device> {
        self.device_list.borrow().clone()
    }

    /// True once the background UDisks2 query has completed at least once.
    #[allow(dead_code)]
    pub fn blocks_loaded(&self) -> bool {
        self.block_loaded.get()
    }
}
