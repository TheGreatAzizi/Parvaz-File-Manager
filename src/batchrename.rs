// SPDX-License-Identifier: GPL-3.0-or-later
//! Batch rename window: edit several file names at once, then apply them.
//!
//! The window lists every selected item with an editable entry pre-filled
//! with its current name. On confirm the (old, new) pairs are handed to the
//! caller, which validates them against the disk and runs the rename job.

use crate::dialogs;
use crate::i18n;
use crate::model;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn path_lexists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// Show the batch rename window for `items` (old path + current name).
/// `on_apply` receives the (old, new) pairs to rename once the user confirms.
pub fn show(
    parent: &impl IsA<gtk::Window>,
    items: &[(PathBuf, String)],
    on_apply: Rc<dyn Fn(Vec<(PathBuf, PathBuf)>)>,
) {
    let window = adw::Window::new();
    window.set_title(Some(i18n::tr("batch_rename_title")));
    window.set_transient_for(Some(parent.as_ref()));
    window.set_modal(true);
    window.set_default_width(620);
    window.set_default_height(560);
    window.add_css_class("parvaz-rename-window");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(i18n::tr("batch_rename_title"), "");
    header.set_title_widget(Some(&title));

    let cancel_btn = gtk::Button::with_label(i18n::tr("cancel"));
    cancel_btn.add_css_class("flat");
    let apply_btn = gtk::Button::with_label(i18n::tr("batch_rename_action"));
    apply_btn.add_css_class("suggested-action");
    header.pack_start(&cancel_btn);
    header.pack_end(&apply_btn);
    toolbar.add_top_bar(&header);

    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    list_box.set_margin_top(10);
    list_box.set_margin_bottom(14);
    list_box.set_margin_start(16);
    list_box.set_margin_end(16);

    // (old path, entry holding the editable new name)
    let rows: Rc<RefCell<Vec<(PathBuf, gtk::Entry)>>> = Rc::new(RefCell::new(Vec::new()));

    for (path, name) in items {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.set_margin_top(3);
        row.set_margin_bottom(3);
        let old = gtk::Label::new(Some(name));
        old.set_width_request(190);
        old.set_xalign(0.0);
        old.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        old.set_max_width_chars(1);
        old.add_css_class("dim-label");
        old.add_css_class("parvaz-rename-old");
        let entry = gtk::Entry::new();
        entry.set_text(name);
        entry.set_hexpand(true);
        row.append(&old);
        row.append(&entry);
        list_box.append(&row);
        rows.borrow_mut().push((path.clone(), entry.clone()));
    }

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_child(Some(&list_box));
    scroller.set_vexpand(true);
    toolbar.set_content(Some(&scroller));
    window.set_content(Some(&toolbar));

    // Validate every entry, then hand the pairs to the caller and close.
    let do_apply = {
        let window = window.clone();
        let rows = rows.clone();
        Rc::new(move || {
            let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            let mut failure: Option<&'static str> = None;
            {
                let rows = rows.borrow();
                for (old_path, entry) in rows.iter() {
                    let name = entry.text().trim().to_string();
                    if !model::valid_file_name(&name) {
                        failure = Some(i18n::tr("invalid_name"));
                        break;
                    }
                    if !seen.insert(name.clone()) {
                        failure = Some(i18n::tr("batch_rename_duplicate"));
                        break;
                    }
                    let Some(parent_dir) = old_path.parent() else {
                        continue;
                    };
                    let new_path = parent_dir.join(&name);
                    if new_path != *old_path {
                        if path_lexists(&new_path) {
                            failure = Some(i18n::tr("name_exists"));
                            break;
                        }
                        pairs.push((old_path.clone(), new_path));
                    }
                }
            }
            if let Some(msg) = failure {
                dialogs::error(&window, i18n::tr("batch_rename_title"), msg);
                return;
            }
            if !pairs.is_empty() {
                on_apply(pairs);
            }
            window.close();
        })
    };

    {
        let win_clone = window.clone();
        cancel_btn.connect_clicked(move |_| {
            win_clone.close();
        });
    }
    {
        let do_apply = do_apply.clone();
        apply_btn.connect_clicked(move |_| do_apply());
    }
    // Enter inside any entry applies the whole batch.
    for (_path, entry) in rows.borrow().iter() {
        let do_apply = do_apply.clone();
        entry.connect_activate(move |_| do_apply());
    }

    // Escape closes the window.
    {
        let key = gtk::EventControllerKey::new();
        let win_clone = window.clone();
        key.connect_key_pressed(move |_, keyval, _, _| {
            if keyval == gtk::gdk::Key::Escape {
                win_clone.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(key);
    }

    window.present();
}