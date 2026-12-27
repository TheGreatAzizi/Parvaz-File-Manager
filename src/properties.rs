// SPDX-License-Identifier: GPL-3.0-or-later
//! Properties window: metadata for one or several selected items, with
//! recursive size / item count computed on a worker thread for folders.

use crate::app::AppState;
use crate::i18n;
use crate::model::{self, FileData};
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stats {
    bytes: u64,
    dirs: u64,
    files: u64,
}

impl Stats {
    fn entries(&self) -> u64 {
        self.dirs + self.files
    }
}

/// Recursively measure the *contents* of `root` (the folder itself is not
/// counted). Symbolic links are never followed, so cycles cannot occur.
fn measure_children(root: &Path) -> Stats {
    let mut stats = Stats::default();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                stats.dirs += 1;
                stack.push(path);
            } else {
                stats.files += 1;
                stats.bytes = stats.bytes.saturating_add(meta.len());
            }
        }
    }
    stats
}

/// Measure the selected items: regular files contribute their own size and
/// selected folders contribute their contents recursively. Trash entries are
/// measured from the metadata GIO already gave us.
fn measure_selection(items: &[FileData]) -> Stats {
    let mut stats = Stats::default();
    for d in items {
        if d.is_trash {
            if !d.is_dir {
                stats.files += 1;
                stats.bytes = stats.bytes.saturating_add(d.size);
            }
            continue;
        }
        if d.is_dir {
            let child = measure_children(&d.path);
            stats.bytes = stats.bytes.saturating_add(child.bytes);
            stats.dirs += child.dirs;
            stats.files += child.files;
        } else {
            stats.files += 1;
            let size = std::fs::symlink_metadata(&d.path)
                .map(|m| m.len())
                .unwrap_or(d.size);
            stats.bytes = stats.bytes.saturating_add(size);
        }
    }
    stats
}

/// Human readable `mode` like `0755 (rwxr-xr-x)`.
fn format_permissions(mode: u32) -> String {
    let bits = mode & 0o7777;
    let mut c = ['-'; 9];
    let flags = [
        (0o400, 0, 'r'),
        (0o200, 1, 'w'),
        (0o100, 2, 'x'),
        (0o040, 3, 'r'),
        (0o020, 4, 'w'),
        (0o010, 5, 'x'),
        (0o004, 6, 'r'),
        (0o002, 7, 'w'),
        (0o001, 8, 'x'),
    ];
    for (mask, idx, ch) in flags {
        if bits & mask != 0 {
            c[idx] = ch;
        }
    }
    if bits & 0o4000 != 0 {
        c[2] = if bits & 0o100 != 0 { 's' } else { 'S' };
    }
    if bits & 0o2000 != 0 {
        c[5] = if bits & 0o010 != 0 { 's' } else { 'S' };
    }
    if bits & 0o1000 != 0 {
        c[8] = if bits & 0o001 != 0 { 't' } else { 'T' };
    }
    let text: String = c.iter().collect();
    format!("{bits:04o} ({text})")
}

fn prop_row(list: &gtk::ListBox, key: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(key);
    row.set_subtitle(value);
    row.set_subtitle_selectable(true);
    row.set_subtitle_lines(4);
    row.set_activatable(false);
    row.add_css_class("parvaz-prop-row");
    list.append(&row);
    row
}

struct WindowParts {
    window: adw::Window,
    list: gtk::ListBox,
    icon: gtk::Image,
    heading: gtk::Label,
    subtitle: gtk::Label,
}

fn build_window(app: &Rc<AppState>, icon: &str, heading: &str, subtitle: &str) -> WindowParts {
    let window = adw::Window::new();
    window.set_title(Some(i18n::tr("properties_title")));
    window.set_transient_for(Some(&app.window));
    window.set_modal(true);
    window.set_default_width(480);
    window.set_default_height(560);
    window.add_css_class("parvaz-properties-window");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(i18n::tr("properties_title"), "");
    header.set_title_widget(Some(&title));
    toolbar.add_top_bar(&header);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(18);
    content.set_margin_bottom(24);
    content.set_margin_start(20);
    content.set_margin_end(20);

    let hero = gtk::Box::new(gtk::Orientation::Vertical, 6);
    hero.set_halign(gtk::Align::Center);

    let icon_image = gtk::Image::from_icon_name(icon);
    icon_image.set_pixel_size(64);
    icon_image.set_halign(gtk::Align::Center);

    let heading_label = gtk::Label::new(Some(heading));
    heading_label.set_wrap(true);
    heading_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    heading_label.set_justify(gtk::Justification::Center);
    heading_label.set_max_width_chars(44);
    heading_label.add_css_class("parvaz-props-title");

    let subtitle_label = gtk::Label::new(Some(subtitle));
    subtitle_label.set_wrap(true);
    subtitle_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    subtitle_label.set_justify(gtk::Justification::Center);
    subtitle_label.set_max_width_chars(48);
    subtitle_label.add_css_class("parvaz-props-subtitle");

    hero.append(&icon_image);
    hero.append(&heading_label);
    hero.append(&subtitle_label);
    content.append(&hero);

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("boxed-list");
    list.add_css_class("parvaz-props-list");
    content.append(&list);

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_propagate_natural_width(true);
    scroller.set_child(Some(&content));
    scroller.set_vexpand(true);
    toolbar.set_content(Some(&scroller));
    window.set_content(Some(&toolbar));

    WindowParts {
        window,
        list,
        icon: icon_image,
        heading: heading_label,
        subtitle: subtitle_label,
    }
}

fn common_parent(items: &[FileData]) -> Option<PathBuf> {
    let mut iter = items.iter().map(|d| {
        if d.is_trash {
            None
        } else {
            d.path.parent().map(|p| p.to_path_buf())
        }
    });
    let first = iter.next()??;
    for other in iter {
        if other.as_deref() != Some(first.as_path()) {
            return None;
        }
    }
    Some(first)
}

pub fn show(app: &Rc<AppState>, items: &[FileData]) {
    if items.is_empty() {
        return;
    }
    if items.len() == 1 {
        show_single(app, &items[0]);
    } else {
        show_multi(app, items);
    }
}

fn show_single(app: &Rc<AppState>, d: &FileData) {
    let icon = if d.is_dir && !d.is_trash {
        "folder-symbolic"
    } else {
        d.icon_name.as_str()
    };
    let subtitle = if d.is_trash {
        i18n::tr("trash").to_string()
    } else {
        d.display_type().to_string()
    };
    let parts = build_window(app, icon, &d.name, &subtitle);
    let list = &parts.list;

    prop_row(list, i18n::tr("props_name"), &d.name);
    if d.is_trash {
        let orig = d
            .orig_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| d.location.clone());
        if !orig.is_empty() {
            prop_row(list, i18n::tr("props_location"), &orig);
        }
        prop_row(list, i18n::tr("preview_deleted"), &model::format_mtime_long(d.mtime));
        let size = if d.is_dir {
            "—".to_string()
        } else {
            model::format_size(d.size)
        };
        prop_row(list, i18n::tr("props_size"), &size);
        parts.window.present();
        return;
    }

    prop_row(list, i18n::tr("preview_kind"), d.display_type());
    let parent = d
        .path
        .parent()
        .map(model::display_path)
        .unwrap_or_else(|| "/".to_string());
    prop_row(list, i18n::tr("props_location"), &parent);

    if d.is_dir {
        let size_row = prop_row(list, i18n::tr("props_size"), i18n::tr("props_calculating"));
        let contains_row = prop_row(list, i18n::tr("props_contains"), i18n::tr("props_calculating"));
        prop_row(list, i18n::tr("props_modified"), &model::format_mtime_long(d.mtime));
        add_permission_row(list, &d.path);

        let path = d.path.clone();
        let weak_size = size_row.downgrade();
        let weak_contains = contains_row.downgrade();
        let weak_window = WeakWindow(parts.window.downgrade());
        let (tx, rx) = mpsc::channel::<Stats>();
        std::thread::spawn(move || {
            let _ = tx.send(measure_children(&path));
        });
        glib::timeout_add_local(Duration::from_millis(30), move || {
            match rx.try_recv() {
                Ok(stats) => {
                    if weak_window.0.upgrade().is_some() {
                        if let Some(row) = weak_size.upgrade() {
                            row.set_subtitle(&model::format_size(stats.bytes));
                        }
                        if let Some(row) = weak_contains.upgrade() {
                            row.set_subtitle(&i18n::folders_files(
                                stats.dirs as usize,
                                stats.files as usize,
                            ));
                        }
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if weak_window.0.upgrade().is_some() {
                        glib::ControlFlow::Continue
                    } else {
                        glib::ControlFlow::Break
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    } else {
        let size = std::fs::symlink_metadata(&d.path)
            .map(|m| m.len())
            .unwrap_or(d.size);
        prop_row(list, i18n::tr("props_size"), &model::format_size(size));
        prop_row(list, i18n::tr("props_modified"), &model::format_mtime_long(d.mtime));
        if d.is_symlink {
            if let Ok(target) = std::fs::read_link(&d.path) {
                prop_row(list, i18n::tr("props_link_target"), &target.to_string_lossy());
            }
        }
        add_permission_row(list, &d.path);
    }

    parts.window.present();
}

fn add_permission_row(list: &gtk::ListBox, path: &Path) {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        let text = format_permissions(meta.permissions().mode());
        prop_row(list, i18n::tr("props_permissions"), &text);
    }
}

fn show_multi(app: &Rc<AppState>, items: &[FileData]) {
    let all_trash = items.iter().all(|d| d.is_trash);
    let subtitle = if all_trash {
        i18n::tr("trash").to_string()
    } else {
        common_parent(items)
            .map(|p| model::display_path(&p))
            .unwrap_or_default()
    };
    let heading = i18n::n_items(items.len());
    let parts = build_window(app, "view-grid-symbolic", &heading, &subtitle);
    let list = &parts.list;

    let total_row = prop_row(list, i18n::tr("props_total_size"), i18n::tr("props_calculating"));
    let items_row = prop_row(list, i18n::tr("props_total_items"), i18n::tr("props_calculating"));
    if !subtitle.is_empty() && !all_trash {
        prop_row(list, i18n::tr("props_location"), &subtitle);
    }

    let selected_dirs = items.iter().filter(|d| d.is_dir).count() as u64;
    let owned: Vec<FileData> = items.to_vec();
    let weak_total = total_row.downgrade();
    let weak_items = items_row.downgrade();
    let weak_window = WeakWindow(parts.window.downgrade());
    let (tx, rx) = mpsc::channel::<Stats>();
    std::thread::spawn(move || {
        let _ = tx.send(measure_selection(&owned));
    });
    glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
        Ok(stats) => {
            if weak_window.0.upgrade().is_some() {
                if let Some(row) = weak_total.upgrade() {
                    row.set_subtitle(&model::format_size(stats.bytes));
                }
                if let Some(row) = weak_items.upgrade() {
                    let total = stats.entries() + selected_dirs;
                    row.set_subtitle(&i18n::n_items(total as usize));
                }
            }
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => {
            if weak_window.0.upgrade().is_some() {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        }
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });

    parts.window.present();
}

/// Tiny newtype so a `glib::WeakRef<adw::Window>` can be moved into the poll.
struct WeakWindow(glib::WeakRef<adw::Window>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_formatting() {
        assert_eq!(format_permissions(0o755), "0755 (rwxr-xr-x)");
        assert_eq!(format_permissions(0o644), "0644 (rw-r--r--)");
        assert_eq!(format_permissions(0o600), "0600 (rw-------)");
        assert_eq!(format_permissions(0o4755), "4755 (rwsr-xr-x)");
        assert_eq!(format_permissions(0o2750), "2750 (rwxr-s---)");
        assert_eq!(format_permissions(0o1777), "1777 (rwxrwxrwt)");
        assert_eq!(format_permissions(0o000), "0000 (---------)");
    }

    #[test]
    fn recursive_measure_counts_hidden_files_and_nested_folders() {
        let root = std::env::temp_dir().join(format!("parvaz-test-props-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.txt"), b"abc").unwrap();
        std::fs::write(root.join("sub/b.txt"), b"abcd").unwrap();
        std::fs::write(root.join("sub/.hidden"), b"abcde").unwrap();

        let stats = measure_children(&root);
        assert_eq!(stats.dirs, 1);
        assert_eq!(stats.files, 3);
        assert_eq!(stats.bytes, 12);
        assert_eq!(stats.entries(), 4);

        let dir_data = model::build_local(root.clone(), "root".into(), String::new());
        let file_data = model::build_local(root.join("a.txt"), "a.txt".into(), String::new());
        let selected = measure_selection(&[dir_data, file_data]);
        assert_eq!(selected.files, 4);
        assert_eq!(selected.dirs, 1);
        assert_eq!(selected.bytes, 15);

        let _ = std::fs::remove_dir_all(&root);
    }
}
