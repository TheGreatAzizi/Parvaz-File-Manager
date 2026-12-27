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
    UDisks { object_path: String },
    /// Found from the kernel (sysfs / mountinfo) when UDisks2 and GIO did not
    /// report it. `device` is the block device node, empty for phones.
    Kernel { device: String },
}

#[derive(Clone)]
pub struct Device {
    pub id: String,
    pub label: String,
    pub tooltip: String,
    pub icon: gio::Icon,
    /// Root of the current mount, when mounted.
    pub mount_path: Option<PathBuf>,
    /// Whether the user may safely unmount this device.
    pub can_unmount: bool,
    pub kind: DeviceKind,
}

impl Device {
    pub fn is_mounted(&self) -> bool {
        self.mount_path.is_some()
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

/// Ask GIO for a friendly name of the volume/drive behind a mount.
fn mount_device_id(mount: &gio::Mount, volume: Option<&gio::Volume>) -> Option<String> {
    volume
        .and_then(|v| v.identifier("unix-device"))
        .or_else(|| {
            mount
                .volume()
                .and_then(|v| v.identifier("unix-device"))
        })
        .map(|s| s.to_string())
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
        out.push(Device {
            id: format!("mount:{}", root_text),
            label,
            tooltip: tip,
            icon,
            mount_path: Some(root),
            can_unmount,
            kind: DeviceKind::Gio {
                volume,
                mount: Some(mount),
            },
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
        out.push(Device {
            id: format!("volume:{}", unix_dev.clone().unwrap_or_else(|| name.clone())),
            label: name,
            tooltip: tip,
            icon: volume.icon(),
            mount_path,
            can_unmount,
            kind: DeviceKind::Gio {
                volume: Some(volume),
                mount: mnt,
            },
        });
    }

    out
}

fn block_to_device(block: &BlockDevice) -> Device {
    let mounted = block.mount_points.first().cloned();
    let icon_name = if block.removable || block.ejectable {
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
    Device {
        id: format!("block:{}", block.object_path),
        label: block.label.clone(),
        tooltip: tip,
        icon: gio::ThemedIcon::new(icon_name).upcast(),
        mount_path: mounted,
        can_unmount,
        kind: DeviceKind::UDisks {
            object_path: block.object_path.clone(),
        },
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
        out.push(Device {
            id: format!("kernel:{dev}"),
            label,
            tooltip: tip,
            icon: gio::ThemedIcon::new(icon).upcast(),
            mount_path,
            can_unmount,
            kind: DeviceKind::Kernel { device: dev },
        });
    }

    // Phones / cameras exposed by GVfs under /run/user/<uid>/gvfs.
    let gvfs = glib::user_runtime_dir().join("gvfs");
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
            out.push(Device {
                id: format!("gvfs:{fname}"),
                label,
                tooltip: i18n::mounted_at(&path.to_string_lossy()),
                icon: gio::ThemedIcon::new(icon).upcast(),
                mount_path: Some(path),
                can_unmount: true,
                kind: DeviceKind::Kernel { device: String::new() },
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
            out.push(Device {
                id: format!("usb:{bus}:{devnum}"),
                label: product,
                tooltip: i18n::tr("phone_not_mounted").to_string(),
                icon: gio::ThemedIcon::new("phone-symbolic").upcast(),
                mount_path: None,
                can_unmount: false,
                kind: DeviceKind::Kernel { device: format!("usb:{bus},{devnum}") },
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
pub fn list_devices(blocks: &[BlockDevice]) -> Vec<Device> {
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
    let mut known_devices = gio_unix_devices.clone();
    for b in blocks {
        known_devices.insert(b.device.clone());
    }
    out.extend(kernel_devices(&known_devices, &mounted_paths));
    out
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

/// Parse a `GetManagedObjects` reply into block devices that have a
/// filesystem and are worth showing in the sidebar.
fn parse_managed_objects(reply: &glib::Variant) -> Vec<BlockDevice> {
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

    // Second pass: filesystems.
    let mut out: Vec<BlockDevice> = Vec::new();
    for i in 0..n_obj {
        let entry = objects.child_value(i);
        let Some(obj_path) = entry.child_value(0).str().map(|s| s.to_string()) else {
            continue;
        };
        let ifaces = entry.child_value(1);
        let mut block_props: Option<glib::Variant> = None;
        let mut fs_props: Option<glib::Variant> = None;
        for j in 0..ifaces.n_children() {
            let ientry = ifaces.child_value(j);
            let name_v = ientry.child_value(0);
            let name = name_v.str().unwrap_or("");
            let props = ientry.child_value(1);
            match name {
                "org.freedesktop.UDisks2.Block" => block_props = Some(props),
                "org.freedesktop.UDisks2.Filesystem" => fs_props = Some(props),
                _ => {}
            }
        }
        let (Some(block), Some(fs)) = (block_props, fs_props) else {
            continue;
        };
        if !obj_path.contains("/block_devices/") {
            continue;
        }
        let usage = dict_get_string(&block, "IdUsage");
        if usage != "filesystem" {
            continue;
        }
        if dict_get_bool(&block, "HintIgnore") {
            continue;
        }
        let hint_system = dict_get_bool(&block, "HintSystem");
        let device = {
            let dev = dict_get_bytes(&block, "Device");
            if dev.is_empty() {
                dict_get_bytes(&block, "PreferredDevice")
            } else {
                dev
            }
        };
        if device.is_empty() {
            continue;
        }
        let fs_label = dict_get_string(&block, "IdLabel");
        let fs_type = dict_get_string(&block, "IdType");
        let fs_uuid = dict_get_string(&block, "IdUUID");
        let drive_path = dict_get_string(&block, "Drive");
        let drive = drives.get(&drive_path);
        let removable = drive.map(|d| d.removable || d.ejectable).unwrap_or(false);
        let ejectable = drive.map(|d| d.ejectable).unwrap_or(false);
        let drive_model = drive.map(|d| d.model.clone()).unwrap_or_default();

        let mut mount_points: Vec<PathBuf> = Vec::new();
        if let Some(mps) = dict_get(&fs, "MountPoints") {
            // aay
            for k in 0..mps.n_children() {
                let raw = variant_bytes(&mps.child_value(k));
                if !raw.is_empty() {
                    mount_points.push(PathBuf::from(raw));
                }
            }
        }
        let size = dict_get_u64(&fs, "Size");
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
            object_path: obj_path,
            device,
            label,
            drive_model,
            fs_type,
            size,
            mount_points,
            removable,
            ejectable,
            hint_system,
        });
    }

    // Stable order: mounted first, then by device node.
    out.sort_by(|a, b| {
        let am = a.mount_points.is_empty();
        let bm = b.mount_points.is_empty();
        am.cmp(&bm).then_with(|| a.device.cmp(&b.device))
    });
    out
}

/// Query UDisks2 on the system bus. Blocks on D-Bus; call from a worker thread.
pub fn fetch_udisks_blocks() -> Vec<BlockDevice> {
    let Ok(conn) = gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>) else {
        return Vec::new();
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
        return Vec::new();
    };
    parse_managed_objects(&reply)
}

/// Keep `conn` alive while subscribed to UDisks2 change notifications.
pub fn watch_udisks(app: Weak<AppState>) -> Option<gio::DBusConnection> {
    let conn = gio::bus_get_sync(gio::BusType::System, None::<&gio::Cancellable>).ok()?;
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
        conn.signal_subscribe(
            Some("org.freedesktop.UDisks2"),
            Some(iface),
            Some(member),
            path,
            None,
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, _| {
                if let Some(a) = weak.upgrade() {
                    crate::sidebar::Sidebar::schedule_rebuild(&a.sidebar);
                }
            },
        );
    }
    Some(conn)
}

/// Also subscribe to UDisks2 object-manager signals even if no connection was
/// available yet: nothing to do, the caller retries on the next rebuild.

// ---------------------------------------------------------------------------
// Mount / unmount / activate
// ---------------------------------------------------------------------------

fn plain_error(e: &glib::Error) -> String {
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
    let v = reply.child_value(0);
    v.str().map(|s| s.to_string())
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
        DeviceKind::UDisks { object_path } => {
            app.toast(&i18n::mounting(&dev.label));
            udisks_call(app, object_path, "Mount", &dev.label, true, None);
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
        DeviceKind::UDisks { object_path } => {
            udisks_call(app, object_path, "Unmount", &dev.label, false, mount_path);
        }
        DeviceKind::Kernel { .. } => {
            if let Some(p) = &mount_path {
                kernel_unmount(app, p);
            }
        }
    }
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
    if dev.is_mounted() {
        menu.append(Some(i18n::tr("open_device")), Some("dev.open"));
        if dev.can_unmount {
            menu.append(Some(i18n::tr("unmount")), Some("dev.unmount"));
        }
    } else {
        menu.append(Some(i18n::tr("mount")), Some("dev.mount"));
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
        let blocks = parse_managed_objects(&reply);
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
}
