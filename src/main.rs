// SPDX-License-Identifier: GPL-3.0-or-later
//! Parvaz — a fast, modern GTK4/libadwaita file manager.

mod archive;
mod app;
mod batchrename;
mod browser;
mod columnview;
mod config;
mod details;
mod devices;
mod fonts;
mod indexsearch;
mod dialogs;
mod fileops;
mod i18n;
mod model;
mod network;
mod openwith;
mod overview;
mod prefs;
mod preview;
mod properties;
mod sidebar;
mod tags;
#[cfg(unix)]
mod terminal;
#[cfg(not(unix))]
#[path = "terminal_stub.rs"]
mod terminal;
mod theme;
mod thumbs;
mod undo;

use app::AppState;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use model::Location;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const APP_ID: &str = "ir.parvaz.Parvaz";

fn main() -> glib::ExitCode {
    i18n::init();
    if adw::init().is_err() {
        eprintln!("parvaz: failed to initialize GTK/libadwaita");
        return glib::ExitCode::FAILURE;
    }

    // Register the bundled Vazirmatn font for this process before any widget
    // is created, so the interface does not depend on system fonts.
    fonts::install();

    if i18n::is_rtl() {
        gtk::Widget::set_default_direction(gtk::TextDirection::Rtl);
    }
    gtk::Window::set_default_icon_name("parvaz");

    let app = adw::Application::new(Some(APP_ID), gio::ApplicationFlags::HANDLES_OPEN);

    let state: Rc<RefCell<Option<Rc<AppState>>>> = Rc::new(RefCell::new(None));
    // Keeps the live theme provider and its file monitors alive for the whole
    // lifetime of the application.
    let theme_holder: Rc<RefCell<Option<Rc<theme::Theme>>>> = Rc::new(RefCell::new(None));

    {
        let app = app.clone();
        let theme_holder = theme_holder.clone();
        app.connect_startup(move |app| {
            *theme_holder.borrow_mut() = Some(theme::Theme::install());
            register_accels(app);
        });
    }

    {
        let state = state.clone();
        app.connect_activate(move |app| {
            let existing: Option<Rc<AppState>> = state.borrow().as_ref().cloned();
            if let Some(s) = existing {
                s.window.present();
            } else {
                ensure_state(app, &state, None);
            }
        });
    }

    {
        let state = state.clone();
        app.connect_open(move |app, files, _hint| {
            let paths: Vec<PathBuf> = files.iter().filter_map(|f| f.path()).collect();
            let existing = state.borrow().as_ref().cloned();
            match existing {
                None => {
                    let first = paths.first().map(|p| p.as_path());
                    ensure_state(app, &state, first);
                    if let Some(s) = state.borrow().as_ref().cloned() {
                        for p in paths.iter().skip(1) {
                            add_path_tab(&s, p);
                        }
                        s.window.present();
                    }
                }
                Some(s) => {
                    s.window.present();
                    if paths.is_empty() {
                        return;
                    }
                    for p in &paths {
                        add_path_tab(&s, p);
                    }
                }
            }
        });
    }

    app.run()
}

fn register_accels(app: &adw::Application) {
    let accels: &[(&str, &[&str])] = &[
        ("win.new-tab", &["<Control>t"]),
        ("win.close-tab", &["<Control>w"]),
        ("win.reopen-tab", &["<Control><Shift>t"]),
        ("win.next-tab", &["<Control>Tab", "<Control>Page_Down"]),
        (
            "win.prev-tab",
            &["<Control><Shift>Tab", "<Control>ISO_Left_Tab", "<Control>Page_Up"],
        ),
        ("win.location", &["<Control>l"]),
        ("win.search", &["<Control>f"]),
        ("win.show-hidden", &["<Control>h"]),
        ("win.preview-pane", &["F3"]),
        ("win.view-mode::list", &["<Control>1"]),
        ("win.view-mode::grid", &["<Control>2"]),
        ("win.view-mode::columns", &["<Control>3"]),
        ("win.sidebar", &["F9"]),
        ("win.split", &["F8"]),
        ("win.refresh", &["F5"]),
        ("win.back", &["<Alt>Left"]),
        ("win.forward", &["<Alt>Right"]),
        ("win.up", &["<Alt>Up"]),
        ("win.open-terminal", &["<Shift>F4"]),
        ("win.embedded-terminal", &["F4"]),
        ("win.indexed-search", &["<Control><Shift>f"]),
        ("win.select-invert", &["<Control><Shift>a"]),
        ("win.select-pattern", &["<Control><Shift>s"]),
        ("win.tags", &["<Control><Shift>g"]),
        ("win.new-folder", &["<Control><Shift>n"]),
        ("win.new-file", &["<Control><Alt>n"]),
        ("win.rename", &["F2"]),
        ("win.copy", &["<Control>c"]),
        ("win.cut", &["<Control>x"]),
        ("win.paste", &["<Control>v"]),
        ("win.undo", &["<Control>z"]),
        ("win.redo", &["<Control><Shift>z", "<Control>y"]),
        ("win.duplicate", &["<Control><Shift>d"]),
        ("win.copy-path", &["<Control><Shift>c"]),
        ("win.trash", &["Delete"]),
        ("win.delete", &["<Shift>Delete"]),
        ("win.select-all", &["<Control>a"]),
        ("win.properties", &["<Alt>Return"]),
        ("win.go-home", &["<Alt>Home"]),
        ("win.settings", &["<Control>comma"]),
        ("win.shortcuts", &["F1"]),
        ("win.quit", &["<Control>q"]),
    ];
    for (action, keys) in accels {
        app.set_accels_for_action(action, keys);
    }
}

fn ensure_state(
    app: &adw::Application,
    slot: &Rc<RefCell<Option<Rc<AppState>>>>,
    initial: Option<&Path>,
) -> Rc<AppState> {
    let existing: Option<Rc<AppState>> = slot.borrow().as_ref().cloned();
    if let Some(s) = existing {
        return s;
    }
    let state = AppState::new(app);
    *slot.borrow_mut() = Some(state.clone());
    state.start(initial);
    state
}

fn add_path_tab(state: &Rc<AppState>, path: &Path) {
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    if resolved.is_dir() {
        state.add_tab(Location::Local(resolved), Vec::new());
    } else if let Some(parent) = resolved.parent() {
        state.add_tab(Location::Local(parent.to_path_buf()), vec![resolved]);
    }
}
