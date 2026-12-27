// SPDX-License-Identifier: GPL-3.0-or-later
//! Small dialogs: confirmations, name prompts, error messages, shortcuts and
//! the about window.

use crate::i18n;
use crate::model;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::time::Duration;

pub fn error(parent: &impl IsA<gtk::Window>, heading: &str, body: &str) {
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(body));
    dialog.add_response("close", i18n::tr("ok"));
    dialog.set_default_response(Some("close"));
    dialog.set_close_response("close");
    dialog.choose(None::<&gio::Cancellable>, |_| {});
}

pub fn confirm<F>(
    parent: &impl IsA<gtk::Window>,
    heading: &str,
    body: &str,
    action_label: &str,
    destructive: bool,
    on_confirm: F,
) where
    F: FnOnce() + 'static,
{
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(body));
    dialog.add_response("cancel", i18n::tr("cancel"));
    dialog.add_response("ok", action_label);
    dialog.set_response_appearance(
        "ok",
        if destructive {
            adw::ResponseAppearance::Destructive
        } else {
            adw::ResponseAppearance::Suggested
        },
    );
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response == "ok" {
            on_confirm();
        }
    });
}

/// Ask for a single path component (file/folder name). The confirm button is
/// disabled while the name is empty or contains `/`.
pub fn prompt_name<F>(
    parent: &impl IsA<gtk::Window>,
    heading: &str,
    body: &str,
    initial: &str,
    ok_label: &str,
    select_stem: bool,
    on_ok: F,
) where
    F: FnOnce(String) + 'static,
{
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(body));
    let entry = gtk::Entry::new();
    entry.set_text(initial);
    entry.set_activates_default(true);
    entry.set_margin_top(6);
    entry.set_max_length(255);
    dialog.set_extra_child(Some(&entry));

    dialog.add_response("cancel", i18n::tr("cancel"));
    dialog.add_response("ok", ok_label);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_response_enabled("ok", model::valid_file_name(initial));

    let dialog_for_change = dialog.clone();
    entry.connect_changed(move |entry| {
        let ok = model::valid_file_name(&entry.text());
        dialog_for_change.set_response_enabled("ok", ok);
    });

    let dialog_for_activate = dialog.clone();
    entry.connect_activate(move |entry| {
        if model::valid_file_name(&entry.text()) {
            dialog_for_activate.response("ok");
        }
    });

    let entry_focus = entry.clone();
    let initial_owned = initial.to_string();
    glib::timeout_add_local_once(Duration::from_millis(90), move || {
        entry_focus.grab_focus();
        let text = entry_focus.text();
        let chars: Vec<char> = text.chars().collect();
        if select_stem {
            if let Some(dot) = initial_owned.rfind('.') {
                if dot > 0 {
                    let stem_len = initial_owned[..dot].chars().count() as i32;
                    entry_focus.select_region(0, stem_len);
                    return;
                }
            }
        }
        entry_focus.select_region(0, chars.len() as i32);
    });

    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response == "ok" {
            let name = entry.text().trim().to_string();
            if model::valid_file_name(&name) {
                on_ok(name);
            }
        }
    });
}

pub fn show_shortcuts(parent: &impl IsA<gtk::Window>) {
    let window = adw::Window::builder()
        .title(i18n::tr("shortcuts_title"))
        .transient_for(parent.as_ref())
        .modal(true)
        .default_width(560)
        .default_height(640)
        .build();
    window.add_css_class("parvaz-shortcuts-window");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(&i18n::tr("shortcuts_title"), "");
    header.set_title_widget(Some(&title));
    toolbar.add_top_bar(&header);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 20);
    content.set_margin_top(16);
    content.set_margin_bottom(22);
    content.set_margin_start(24);
    content.set_margin_end(24);

    let sections: [(&str, &[(&str, &str)]); 3] = [
        (
            "sc_general",
            &[
                ("sc_new_tab_sc", "<Control>t"),
                ("sc_close_tab_sc", "<Control>w"),
                ("sc_reopen_tab_sc", "<Control><Shift>t"),
                ("sc_next_tab_sc", "<Control>Tab"),
                ("sc_prev_tab_sc", "<Control><Shift>Tab"),
                ("sc_location_sc", "<Control>l"),
                ("sc_search_sc", "<Control>f"),
                ("sc_hidden_sc", "<Control>h"),
                ("sc_preview_sc", "F3"),
                ("sc_list_sc", "<Control>1"),
                ("sc_grid_sc", "<Control>2"),
                ("sc_columns_sc", "<Control>3"),
                ("sc_sidebar_sc", "F9"),
                ("sc_split_sc", "F8"),
                ("sc_refresh_sc", "F5"),
                ("sc_shortcuts_sc", "F1"),
                ("sc_settings_sc", "<Control>comma"),
            ],
        ),
        (
            "sc_navigation",
            &[
                ("sc_back_sc", "<Alt>Left"),
                ("sc_forward_sc", "<Alt>Right"),
                ("sc_up_sc", "<Alt>Up"),
                ("sc_home_sc", "<Alt>Home"),
                ("sc_open_sc", "Return"),
                ("sc_open_tab_sc", "<Control>Return"),
                ("sc_terminal_sc", "F4"),
            ],
        ),
        (
            "sc_files",
            &[
                ("sc_new_folder_sc", "<Control><Shift>n"),
                ("sc_new_file_sc", "<Control><Alt>n"),
                ("sc_rename_sc", "F2"),
                ("sc_copy_sc", "<Control>c"),
                ("sc_cut_sc", "<Control>x"),
                ("sc_paste_sc", "<Control>v"),
                ("sc_undo_sc", "<Control>z"),
                ("sc_redo_sc", "<Control><Shift>z"),
                ("sc_duplicate_sc", "<Control><Shift>d"),
                ("sc_copy_path_sc", "<Control><Shift>c"),
                ("sc_trash_sc", "Delete"),
                ("sc_delete_sc", "<Shift>Delete"),
                ("sc_properties_sc", "<Alt>Return"),
                ("sc_select_all_sc", "<Control>a"),
            ],
        ),
    ];

    for (title_key, rows) in sections {
        let section = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let title = gtk::Label::new(None);
        title.set_markup(&format!("<b>{}</b>", i18n::tr(title_key)));
        title.set_xalign(0.0);
        title.add_css_class("parvaz-shortcuts-heading");
        section.append(&title);

        let grid = gtk::Grid::new();
        grid.set_column_spacing(28);
        grid.set_row_spacing(10);
        for (i, (label_key, accel)) in rows.iter().enumerate() {
            let name = gtk::Label::new(Some(i18n::tr(label_key)));
            name.set_xalign(0.0);
            name.set_hexpand(true);
            let shortcut = gtk::ShortcutLabel::new(accel);
            shortcut.set_halign(gtk::Align::End);
            shortcut.set_valign(gtk::Align::Center);
            grid.attach(&name, 0, i as i32, 1, 1);
            grid.attach(&shortcut, 1, i as i32, 1, 1);
        }
        section.append(&grid);
        content.append(&section);
    }

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_propagate_natural_width(true);
    scroller.set_child(Some(&content));
    scroller.set_overlay_scrolling(false);
    scroller.set_vexpand(true);
    toolbar.set_content(Some(&scroller));
    window.set_content(Some(&toolbar));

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

    window.present();
}

pub fn show_about(parent: &impl IsA<gtk::Window>) {
    let about = adw::AboutWindow::builder()
        .application_name("Parvaz")
        .application_icon("parvaz")
        .developer_name(i18n::tr("about_developer"))
        .developers(["M.M.Azizi https://github.com/TheGreatAzizi"])
        .version(env!("CARGO_PKG_VERSION"))
        .comments(i18n::tr("about_comments"))
        .website("https://github.com/TheGreatAzizi/Parvaz-File-Manager")
        .issue_url("https://github.com/TheGreatAzizi/Parvaz-File-Manager/issues")
        .copyright("Copyright © 2026 M.M.Azizi")
        .license_type(gtk::License::Gpl30)
        .build();
    about.set_transient_for(Some(parent.as_ref()));
    about.set_modal(true);
    about.present();
}
