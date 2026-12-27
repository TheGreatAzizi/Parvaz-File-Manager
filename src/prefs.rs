// SPDX-License-Identifier: GPL-3.0-or-later
//! Preferences window (bilingual, live-updating).
//!
//! Every control writes straight through [`AppState`] setters, which persist
//! to `~/.config/parvaz/settings.ini` and update all open windows/tabs.

use crate::app::AppState;
use crate::config::ViewMode;
use crate::dialogs;
use crate::i18n;
use crate::model;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

pub struct Preferences {
    pub window: adw::PreferencesWindow,
    pins_group: adw::PreferencesGroup,
    pins_rows: RefCell<Vec<gtk::Widget>>,
    terminal_row: adw::EntryRow,
    app: Weak<AppState>,
}

fn switch_row(title_key: &'static str, subtitle_key: &'static str, active: bool) -> adw::SwitchRow {
    let row = adw::SwitchRow::new();
    row.set_title(i18n::tr(title_key));
    row.set_subtitle(i18n::tr(subtitle_key));
    row.set_active(active);
    row
}

fn combo_row(title_key: &'static str, subtitle_key: &'static str, options: &[&str], selected: u32) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(i18n::tr(title_key));
    row.set_subtitle(i18n::tr(subtitle_key));
    let model = gtk::StringList::new(options);
    row.set_model(Some(&model));
    let expr = gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    );
    row.set_expression(Some(&expr));
    row.set_selected(selected);
    row
}

fn bind_switch<F>(row: &adw::SwitchRow, weak: &Weak<AppState>, apply: F)
where
    F: Fn(&Rc<AppState>, bool) + 'static,
{
    let weak = weak.clone();
    row.connect_active_notify(move |row| {
        if let Some(app) = weak.upgrade() {
            apply(&app, row.is_active());
        }
    });
}

fn bind_combo<F>(row: &adw::ComboRow, weak: &Weak<AppState>, apply: F)
where
    F: Fn(&Rc<AppState>, u32) + 'static,
{
    let weak = weak.clone();
    row.connect_selected_notify(move |row| {
        let selected = row.selected();
        if let Some(app) = weak.upgrade() {
            apply(&app, selected);
        }
    });
}

fn grid_size_index(size: i32) -> u32 {
    if size <= 36 {
        0
    } else if size <= 56 {
        1
    } else {
        2
    }
}

impl Preferences {
    /// Show the (single) preferences window, creating it on first use.
    pub fn show(app: &Rc<AppState>) -> Rc<Self> {
        if let Some(existing) = app.prefs.borrow().as_ref().cloned() {
            existing.present();
            return existing;
        }
        let prefs = Rc::new(Self::build(app));
        *app.prefs.borrow_mut() = Some(prefs.clone());
        prefs.rebuild_pins();
        prefs.window.present();
        prefs
    }

    /// Bring an existing preferences window back and re-sync dynamic rows.
    pub fn present(&self) {
        if let Some(app) = self.app.upgrade() {
            self.terminal_row.set_text(&app.config_snapshot().terminal);
        }
        self.rebuild_pins();
        self.window.present();
    }

    fn build(app: &Rc<AppState>) -> Self {
        let cfg = app.config_snapshot();
        let weak = Rc::downgrade(app);

        let window = adw::PreferencesWindow::new();
        window.set_title(Some(i18n::tr("preferences")));
        window.set_transient_for(Some(&app.window));
        window.set_modal(false);
        window.set_search_enabled(true);
        window.set_default_width(760);
        window.set_default_height(780);
        window.set_hide_on_close(true);
        window.add_css_class("parvaz-preferences");

        // ------------------------------------------------------------- General
        let general = adw::PreferencesPage::new();
        general.set_title(i18n::tr("pref_general"));
        general.set_icon_name(Some("preferences-system-symbolic"));

        let behavior = adw::PreferencesGroup::new();
        behavior.set_title(i18n::tr("pref_behavior"));

        let r = switch_row("pref_show_hidden", "pref_show_hidden_desc", cfg.show_hidden);
        bind_switch(&r, &weak, |app, v| app.set_show_hidden(v));
        behavior.add(&r);

        let r = switch_row("pref_folders_first", "pref_folders_first_desc", cfg.folders_first);
        bind_switch(&r, &weak, |app, v| app.set_folders_first(v));
        behavior.add(&r);

        let r = switch_row("pref_single_click", "pref_single_click_desc", cfg.single_click);
        bind_switch(&r, &weak, |app, v| app.set_single_click(v));
        behavior.add(&r);

        let r = switch_row("pref_confirm_trash", "pref_confirm_trash_desc", cfg.confirm_trash);
        bind_switch(&r, &weak, |app, v| app.set_confirm_trash(v));
        behavior.add(&r);

        let r = switch_row("pref_restore_session", "pref_restore_session_desc", cfg.restore_session);
        bind_switch(&r, &weak, |app, v| app.set_restore_session(v));
        behavior.add(&r);

        general.add(&behavior);
        window.add(&general);

        // --------------------------------------------------------------- Views
        let views = adw::PreferencesPage::new();
        views.set_title(i18n::tr("pref_views"));
        views.set_icon_name(Some("view-grid-symbolic"));

        let defaults = adw::PreferencesGroup::new();
        defaults.set_title(i18n::tr("pref_view_defaults"));

        let view_row = combo_row(
            "pref_view_mode",
            "pref_view_mode_desc",
            &[
                i18n::tr("pref_view_list"),
                i18n::tr("pref_view_grid"),
                i18n::tr("pref_view_columns"),
            ],
            match cfg.view {
                ViewMode::Grid => 1,
                ViewMode::Columns => 2,
                ViewMode::List => 0,
            },
        );
        bind_combo(&view_row, &weak, |app, idx| {
            app.set_view_mode(match idx {
                1 => ViewMode::Grid,
                2 => ViewMode::Columns,
                _ => ViewMode::List,
            });
        });
        defaults.add(&view_row);

        let preview_row = switch_row("pref_preview_pane", "pref_preview_pane_desc", cfg.preview);
        bind_switch(&preview_row, &weak, |app, v| app.set_preview(v));
        defaults.add(&preview_row);

        let size_row = combo_row(
            "pref_grid_size",
            "pref_grid_size_desc",
            &[
                i18n::tr("pref_grid_small"),
                i18n::tr("pref_grid_medium"),
                i18n::tr("pref_grid_large"),
            ],
            grid_size_index(cfg.grid_icon_size),
        );
        bind_combo(&size_row, &weak, |app, idx| {
            app.set_grid_icon_size(match idx {
                0 => 32,
                1 => 48,
                _ => 72,
            });
        });
        defaults.add(&size_row);

        let search_row = switch_row(
            "pref_search_subfolders",
            "pref_search_subfolders_desc",
            cfg.search_subfolders,
        );
        bind_switch(&search_row, &weak, |app, v| app.set_search_subfolders(v));
        defaults.add(&search_row);

        views.add(&defaults);
        window.add(&views);

        // ---------------------------------------------------------- Appearance
        let appearance = adw::PreferencesPage::new();
        appearance.set_title(i18n::tr("pref_appearance"));
        appearance.set_icon_name(Some("applications-graphics-symbolic"));

        let theme_group = adw::PreferencesGroup::new();
        theme_group.set_title(i18n::tr("pref_theme_group"));
        let theme_idx = match cfg.theme_mode.as_str() {
            "dark" => 1,
            "light" => 2,
            _ => 0,
        };
        let theme_row = combo_row(
            "pref_theme_source",
            "pref_theme_desc",
            &[
                i18n::tr("pref_theme_noctalia"),
                i18n::tr("pref_theme_dark"),
                i18n::tr("pref_theme_light"),
            ],
            theme_idx,
        );
        bind_combo(&theme_row, &weak, |app, idx| {
            app.set_theme_mode(match idx {
                1 => "dark",
                2 => "light",
                _ => "noctalia",
            });
        });
        theme_group.add(&theme_row);
        appearance.add(&theme_group);

        let language_group = adw::PreferencesGroup::new();
        language_group.set_title(i18n::tr("pref_language_group"));
        let lang_idx = match cfg.language.as_str() {
            "en" => 1,
            "fa" => 2,
            _ => 0,
        };
        let lang_row = combo_row(
            "pref_language",
            "pref_language_desc",
            &[i18n::tr("pref_lang_system"), "English", "فارسی"],
            lang_idx,
        );
        bind_combo(&lang_row, &weak, |app, idx| {
            app.set_language_choice(match idx {
                1 => "en",
                2 => "fa",
                _ => "system",
            });
        });
        language_group.add(&lang_row);
        appearance.add(&language_group);
        window.add(&appearance);

        // -------------------------------------------------------- Files & Tools
        let tools = adw::PreferencesPage::new();
        tools.set_title(i18n::tr("pref_tools"));
        tools.set_icon_name(Some("utilities-terminal-symbolic"));

        let terminal_group = adw::PreferencesGroup::new();
        terminal_group.set_title(i18n::tr("pref_terminal_group"));
        terminal_group.set_description(Some(i18n::tr("pref_terminal_desc")));

        let terminal_row = adw::EntryRow::new();
        terminal_row.set_title(i18n::tr("pref_terminal"));
        terminal_row.set_text(&cfg.terminal);
        terminal_row.set_show_apply_button(true);
        {
            let weak = weak.clone();
            terminal_row.connect_apply(move |row| {
                if let Some(app) = weak.upgrade() {
                    app.set_terminal_command(&row.text());
                }
            });
        }
        {
            let weak = weak.clone();
            terminal_row.connect_entry_activated(move |row| {
                if let Some(app) = weak.upgrade() {
                    app.set_terminal_command(&row.text());
                }
            });
        }
        terminal_group.add(&terminal_row);
        tools.add(&terminal_group);

        let pins_group = adw::PreferencesGroup::new();
        pins_group.set_title(i18n::tr("pref_pins_group"));
        tools.add(&pins_group);

        let help_group = adw::PreferencesGroup::new();
        help_group.set_title(i18n::tr("pref_help_group"));

        let shortcuts_row = adw::ActionRow::new();
        shortcuts_row.set_title(i18n::tr("pref_shortcuts"));
        shortcuts_row.set_subtitle(i18n::tr("pref_shortcuts_desc"));
        let arrow = gtk::Image::from_icon_name("go-next-symbolic");
        arrow.set_valign(gtk::Align::Center);
        shortcuts_row.add_suffix(&arrow);
        {
            let win = window.clone();
            shortcuts_row.connect_activated(move |_| {
                dialogs::show_shortcuts(&win);
            });
        }
        help_group.add(&shortcuts_row);

        let about_row = adw::ActionRow::new();
        about_row.set_title(i18n::tr("pref_about"));
        about_row.set_subtitle(i18n::tr("pref_about_desc"));
        let arrow = gtk::Image::from_icon_name("go-next-symbolic");
        arrow.set_valign(gtk::Align::Center);
        about_row.add_suffix(&arrow);
        {
            let win = window.clone();
            about_row.connect_activated(move |_| {
                dialogs::show_about(&win);
            });
        }
        help_group.add(&about_row);
        tools.add(&help_group);
        window.add(&tools);

        // Persist a terminal command typed into the row when the window is
        // closed without pressing Apply.
        {
            let weak = weak.clone();
            let row = terminal_row.clone();
            window.connect_close_request(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.set_terminal_command(&row.text());
                }
                gtk::glib::Propagation::Proceed
            });
        }

        Self {
            window,
            pins_group,
            pins_rows: RefCell::new(Vec::new()),
            terminal_row,
            app: weak,
        }
    }

    fn rebuild_pins(&self) {
        for widget in self.pins_rows.borrow_mut().drain(..) {
            self.pins_group.remove(&widget);
        }
        let pins: Vec<PathBuf> = self
            .app
            .upgrade()
            .map(|app| {
                app.pinned_folders()
                    .into_iter()
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();

        let mut rows: Vec<gtk::Widget> = Vec::new();
        if pins.is_empty() {
            let row = adw::ActionRow::new();
            row.set_title(i18n::tr("pref_no_pins"));
            row.set_activatable(false);
            self.pins_group.add(&row);
            rows.push(row.upcast());
        } else {
            for path in &pins {
                let row = adw::ActionRow::new();
                row.set_title(&model::display_path(path));
                row.set_subtitle(&path.to_string_lossy());
                row.set_subtitle_selectable(true);
                row.set_activatable(false);
                let icon = gtk::Image::from_icon_name("folder-symbolic");
                icon.set_valign(gtk::Align::Center);
                row.add_prefix(&icon);

                let remove = gtk::Button::with_label(i18n::tr("unpin_sidebar"));
                remove.add_css_class("flat");
                remove.set_valign(gtk::Align::Center);
                remove.set_tooltip_text(Some(&path.to_string_lossy()));
                {
                    let weak = self.app.clone();
                    let path = path.clone();
                    remove.connect_clicked(move |_| {
                        if let Some(app) = weak.upgrade() {
                            app.remove_bookmark(&path);
                        }
                    });
                }
                row.add_suffix(&remove);
                self.pins_group.add(&row);
                rows.push(row.upcast());
            }
        }

        // Clear all pinned folders (with confirmation) ----------------
        let clear_row = adw::ActionRow::new();
        clear_row.set_title(i18n::tr("pref_clear_pins"));
        clear_row.set_subtitle(i18n::tr("pref_clear_pins_desc"));
        clear_row.set_activatable(false);
        let clear_btn = gtk::Button::with_label(i18n::tr("clear"));
        clear_btn.add_css_class("flat");
        clear_btn.set_valign(gtk::Align::Center);
        clear_btn.set_sensitive(!pins.is_empty());
        {
            let weak = self.app.clone();
            let win = self.window.clone();
            clear_btn.connect_clicked(move |_| {
                let Some(app) = weak.upgrade() else { return };
                let weak_confirm = Rc::downgrade(&app);
                dialogs::confirm(
                    &win,
                    i18n::tr("clear_pins_title"),
                    i18n::tr("clear_pins_body"),
                    i18n::tr("clear"),
                    true,
                    move || {
                        if let Some(app) = weak_confirm.upgrade() {
                            app.clear_bookmarks();
                        }
                    },
                );
            });
        }
        clear_row.add_suffix(&clear_btn);
        self.pins_group.add(&clear_row);
        rows.push(clear_row.upcast());

        *self.pins_rows.borrow_mut() = rows;
    }
}
