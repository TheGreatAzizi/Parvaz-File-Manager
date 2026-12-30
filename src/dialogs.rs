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
                ("sc_indexed_search_sc", "<Control><Shift>f"),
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
                ("sc_terminal_sc", "<Shift>F4"),
                ("sc_embedded_terminal_sc", "F4"),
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
                ("sc_select_invert_sc", "<Control><Shift>a"),
                ("sc_select_pattern_sc", "<Control><Shift>s"),
                ("sc_tags_sc", "<Control><Shift>g"),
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

/// Ask for a masked passphrase (for example a LUKS unlock key).
pub fn prompt_passphrase<F>(
    parent: &impl IsA<gtk::Window>,
    heading: &str,
    body: &str,
    ok_label: &str,
    on_ok: F,
) where
    F: FnOnce(String) + 'static,
{
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(body));
    let entry = gtk::PasswordEntry::new();
    entry.set_placeholder_text(Some(i18n::tr("passphrase")));
    entry.set_show_peek_icon(true);
    entry.set_activates_default(true);
    entry.set_margin_top(6);
    dialog.set_extra_child(Some(&entry));

    dialog.add_response("cancel", i18n::tr("cancel"));
    dialog.add_response("ok", ok_label);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_response_enabled("ok", false);

    let d2 = dialog.clone();
    entry.connect_changed(move |entry| {
        d2.set_response_enabled("ok", !entry.text().is_empty());
    });
    let d3 = dialog.clone();
    entry.connect_activate(move |entry| {
        if !entry.text().is_empty() {
            d3.response("ok");
        }
    });

    let focus = entry.clone();
    glib::timeout_add_local_once(Duration::from_millis(90), move || {
        focus.grab_focus();
    });
    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response == "ok" {
            let pass = entry.text().to_string();
            if !pass.is_empty() {
                on_ok(pass);
            }
        }
    });
}

/// Ask for free text (patterns, etc.).
pub fn prompt_text<F>(
    parent: &impl IsA<gtk::Window>,
    heading: &str,
    body: &str,
    initial: &str,
    ok_label: &str,
    on_ok: F,
) where
    F: FnOnce(String) + 'static,
{
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(body));
    let entry = gtk::Entry::new();
    entry.set_text(initial);
    entry.set_activates_default(true);
    entry.set_margin_top(6);
    dialog.set_extra_child(Some(&entry));
    dialog.add_response("cancel", i18n::tr("cancel"));
    dialog.add_response("ok", ok_label);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    let d2 = dialog.clone();
    entry.connect_activate(move |_| d2.response("ok"));
    let focus = entry.clone();
    glib::timeout_add_local_once(Duration::from_millis(90), move || {
        focus.grab_focus();
        focus.select_region(0, -1);
    });
    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response == "ok" {
            on_ok(entry.text().to_string());
        }
    });
}

/// Show read-only text (checksums) with a copy button.
pub fn show_text(parent: &impl IsA<gtk::Window>, heading: &str, text: &str) {
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), None);
    let label = gtk::Label::new(Some(text));
    label.set_selectable(true);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::Char);
    label.add_css_class("parvaz-checksum");
    label.set_direction(gtk::TextDirection::Ltr);
    dialog.set_extra_child(Some(&label));
    dialog.add_response("copy", i18n::tr("copy"));
    dialog.add_response("close", i18n::tr("close"));
    dialog.set_close_response("close");
    let owned = text.to_string();
    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response == "copy" {
            if let Some(display) = gtk::gdk::Display::default() {
                display.clipboard().set_text(&owned);
            }
        }
    });
}

/// Tags and star rating editor.
pub fn tags_dialog<F>(
    parent: &impl IsA<gtk::Window>,
    initial_tags: &str,
    initial_rating: u8,
    known: &[String],
    on_ok: F,
) where
    F: FnOnce(String, u8) + 'static,
{
    let dialog = adw::MessageDialog::new(
        Some(parent),
        Some(i18n::tr("tags_rating")),
        Some(i18n::tr("tags_hint")),
    );
    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let entry = gtk::Entry::new();
    entry.set_text(initial_tags);
    entry.set_placeholder_text(Some(i18n::tr("tags_placeholder")));
    entry.set_activates_default(true);
    content.append(&entry);
    if !known.is_empty() {
        let hint = gtk::Label::new(Some(&format!("{}: {}", i18n::tr("known_tags"), known.join("، "))));
        hint.set_wrap(true);
        hint.set_xalign(0.0);
        hint.add_css_class("dim-label");
        content.append(&hint);
    }
    let rating_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    rating_row.set_halign(gtk::Align::Center);
    let rating = std::rc::Rc::new(std::cell::Cell::new(initial_rating.min(5)));
    let buttons: std::rc::Rc<Vec<gtk::Button>> = std::rc::Rc::new(
        (1..=5)
            .map(|_| {
                let b = gtk::Button::new();
                b.add_css_class("flat");
                b.add_css_class("parvaz-star");
                b
            })
            .collect(),
    );
    let refresh = {
        let buttons = buttons.clone();
        let rating = rating.clone();
        move || {
            for (i, b) in buttons.iter().enumerate() {
                let on = (i as u8) < rating.get();
                b.set_label(if on { "★" } else { "☆" });
            }
        }
    };
    for (i, b) in buttons.iter().enumerate() {
        let rating = rating.clone();
        let refresh = refresh.clone();
        b.connect_clicked(move |_| {
            let value = i as u8 + 1;
            // Clicking the current rating again clears it.
            rating.set(if rating.get() == value { 0 } else { value });
            refresh();
        });
        rating_row.append(b);
    }
    refresh();
    content.append(&rating_row);
    dialog.set_extra_child(Some(&content));
    dialog.add_response("cancel", i18n::tr("cancel"));
    dialog.add_response("clear", i18n::tr("clear_tags"));
    dialog.add_response("ok", i18n::tr("save"));
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    let d2 = dialog.clone();
    entry.connect_activate(move |_| d2.response("ok"));
    let focus = entry.clone();
    glib::timeout_add_local_once(Duration::from_millis(90), move || { focus.grab_focus(); });
    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response == "ok" {
            on_ok(entry.text().to_string(), rating.get());
        } else if response == "clear" {
            on_ok(String::new(), 0);
        }
    });
}

/// Choose an installed application to open one or more files with.
pub fn open_with<F>(
    parent: &impl IsA<gtk::Window>,
    file_label: &str,
    apps: Vec<gio::AppInfo>,
    default_app: Option<&gio::AppInfo>,
    on_open: F,
) where
    F: FnOnce(gio::AppInfo, bool) + 'static,
{
    let body = format!(
        "{} {}",
        i18n::tr("open_with_choose"),
        file_label
    );
    let dialog = adw::MessageDialog::new(
        Some(parent),
        Some(i18n::tr("open_with_title")),
        Some(&body),
    );
    dialog.set_body_use_markup(false);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    content.set_size_request(380, -1);
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.add_css_class("boxed-list");

    let mut default_idx = 0usize;
    for (i, app) in apps.iter().enumerate() {
        let row = adw::ActionRow::new();
        row.set_title(&app.name());
        row.set_activatable(true);
        let icon = match app.icon() {
            Some(icon) => gtk::Image::from_gicon(&icon),
            None => gtk::Image::from_icon_name("application-x-executable"),
        };
        icon.set_pixel_size(32);
        row.add_prefix(&icon);
        if default_app.map(|d| d.equal(app)).unwrap_or(false) {
            default_idx = i;
            let badge = gtk::Label::new(Some(i18n::tr("default_app")));
            badge.add_css_class("dim-label");
            row.add_suffix(&badge);
        }
        list.append(&row);
    }
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_min_content_height(200);
    scroll.set_max_content_height(320);
    scroll.set_propagate_natural_height(true);
    scroll.set_child(Some(&list));
    content.append(&scroll);

    let remember = gtk::CheckButton::with_label(i18n::tr("always_use_app"));
    content.append(&remember);
    dialog.set_extra_child(Some(&content));

    dialog.add_response("cancel", i18n::tr("cancel"));
    dialog.add_response("open", i18n::tr("open"));
    dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("open"));
    dialog.set_close_response("cancel");

    if let Some(row) = list.row_at_index(default_idx as i32) {
        list.select_row(Some(&row));
    }

    {
        let dlg = dialog.clone();
        list.connect_row_activated(move |_, _| dlg.response("open"));
    }
    let list_focus = list.clone();
    glib::timeout_add_local_once(Duration::from_millis(100), move || {
        if list_focus.root().is_some() {
            list_focus.grab_focus();
        }
    });

    let selected_list = list.clone();
    let remember_btn = remember.clone();
    dialog.choose(None::<&gio::Cancellable>, move |response| {
        if response != "open" {
            return;
        }
        let Some(row) = selected_list.selected_row() else {
            return;
        };
        let Some(app) = apps.get(row.index() as usize).cloned() else {
            return;
        };
        on_open(app, remember_btn.is_active());
    });
}

/// A search window listing paths; activating a row opens it.
pub fn search_window<Q, S, O>(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    hint: &str,
    query: Q,
    status: S,
    on_open: O,
) where
    Q: Fn(&str) -> Vec<(std::path::PathBuf, String)> + 'static,
    S: Fn() -> String + 'static,
    O: Fn(std::path::PathBuf) + 'static,
{
    let window = adw::Window::new();
    window.set_transient_for(Some(parent));
    window.set_title(Some(title));
    window.set_default_size(640, 460);
    window.add_css_class("parvaz-window");

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(title, "")));
    toolbar.add_top_bar(&header);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.set_margin_top(10);
    content.set_margin_bottom(10);
    content.set_margin_start(12);
    content.set_margin_end(12);
    let entry = gtk::SearchEntry::new();
    entry.set_placeholder_text(Some(hint));
    entry.set_hexpand(true);
    content.append(&entry);
    let status_label = gtk::Label::new(Some(&status()));
    status_label.set_xalign(0.0);
    status_label.add_css_class("dim-label");
    content.append(&status_label);

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.add_css_class("boxed-list");
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));
    content.append(&scroll);
    toolbar.set_content(Some(&content));
    window.set_content(Some(&toolbar));

    let paths: std::rc::Rc<std::cell::RefCell<Vec<std::path::PathBuf>>> = Default::default();
    let query = std::rc::Rc::new(query);
    let status = std::rc::Rc::new(status);
    let on_open = std::rc::Rc::new(on_open);

    let refill = {
        let list = list.clone();
        let paths = paths.clone();
        let query = query.clone();
        let status = status.clone();
        let status_label = status_label.clone();
        move |text: &str| {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let rows = query(text);
            let mut stored = Vec::new();
            for (path, extra) in rows {
                let row_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
                row_box.set_margin_top(4);
                row_box.set_margin_bottom(4);
                row_box.set_margin_start(8);
                row_box.set_margin_end(8);
                let name = gtk::Label::new(Some(
                    &path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                ));
                name.set_xalign(0.0);
                let mut sub = model::display_path(path.parent().unwrap_or(&path));
                if !extra.is_empty() {
                    sub = format!("{extra}   {sub}");
                }
                let where_ = gtk::Label::new(Some(&sub));
                where_.set_xalign(0.0);
                where_.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                where_.add_css_class("dim-label");
                row_box.append(&name);
                row_box.append(&where_);
                list.append(&row_box);
                stored.push(path);
            }
            *paths.borrow_mut() = stored;
            let st = status();
            status_label.set_text(&st);
            status_label.set_visible(!st.is_empty());
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
        }
    };
    refill("");

    {
        let refill = refill.clone();
        entry.connect_search_changed(move |e| refill(&e.text()));
    }
    // Refresh while the index is still being built.
    {
        let entry = entry.clone();
        let refill = refill.clone();
        let weak = window.downgrade();
        glib::timeout_add_local(Duration::from_millis(700), move || {
            if weak.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            let text = entry.text().to_string();
            if !text.trim().is_empty() {
                refill(&text);
            } else {
                refill("");
            }
            glib::ControlFlow::Continue
        });
    }
    let open_row = {
        let paths = paths.clone();
        let on_open = on_open.clone();
        let window = window.clone();
        move |index: i32| {
            let path = paths.borrow().get(index as usize).cloned();
            if let Some(path) = path {
                on_open(path);
                window.close();
            }
        }
    };
    {
        let open_row = open_row.clone();
        list.connect_row_activated(move |_, row| open_row(row.index()));
    }
    {
        let list = list.clone();
        entry.connect_activate(move |_| {
            if let Some(row) = list.selected_row() {
                row.activate();
            }
        });
    }
    {
        let entry_focus = entry.clone();
        glib::timeout_add_local_once(Duration::from_millis(90), move || { entry_focus.grab_focus(); });
    }
    window.present();
}

