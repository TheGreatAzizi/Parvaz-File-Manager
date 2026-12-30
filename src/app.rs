// SPDX-License-Identifier: GPL-3.0-or-later
//! Application state: window, header bar, tabs, sidebar, actions, menus and
//! system clipboard integration.

use crate::browser::Browser;
use crate::config::{Config, SortColumn, ViewMode};
use crate::dialogs;
use crate::i18n;
use crate::model::{Location, SortState};
use crate::prefs;
use crate::sidebar::Sidebar;
use crate::theme;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::glib::variant::ToVariant;
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

/// File-list payload of the system clipboard (GNOME/KDE `x-special` text form).
#[derive(Clone, Debug)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

pub struct AppState {
    pub window: adw::ApplicationWindow,
    pub header: adw::HeaderBar,
    pub toast_overlay: adw::ToastOverlay,
    pub tab_view: adw::TabView,
    pub sidebar: Rc<Sidebar>,
    sidebar_revealer: gtk::Revealer,
    sidebar_button: gtk::ToggleButton,
    pub browsers: RefCell<HashMap<usize, Rc<Browser>>>,
    closed_tabs: RefCell<Vec<Location>>,
    clip: RefCell<Option<Clip>>,
    /// The panel the user is currently working in (last click / keyboard
    /// focus), used so shortcuts and menus follow the focused split panel.
    control: RefCell<Option<Weak<Browser>>>,
    config: RefCell<Config>,
    pub sort_state: Cell<SortState>,
    pub view_mode: Cell<ViewMode>,
    pub show_hidden: Cell<bool>,
    pub preview_on: Cell<bool>,
    pub sidebar_on: Cell<bool>,
    pub folders_first: Cell<bool>,
    pub single_click: Cell<bool>,
    pub search_subfolders: Cell<bool>,
    pub grid_icon_size: Cell<i32>,
    pub prefs: RefCell<Option<Rc<prefs::Preferences>>>,
    actions: RefCell<HashMap<&'static str, gio::SimpleAction>>,
    syncing: Cell<bool>,
    history: RefCell<crate::undo::History>,
    pub terminal: Rc<crate::terminal::TerminalPanel>,
}

pub fn column_key(col: SortColumn) -> &'static str {
    match col {
        SortColumn::Name => "name",
        SortColumn::Size => "size",
        SortColumn::Type => "type",
        SortColumn::Modified => "modified",
    }
}

pub fn column_from_key(s: &str) -> SortColumn {
    match s {
        "size" => SortColumn::Size,
        "type" => SortColumn::Type,
        "modified" => SortColumn::Modified,
        _ => SortColumn::Name,
    }
}

pub fn view_key(view: ViewMode) -> &'static str {
    match view {
        ViewMode::List => "list",
        ViewMode::Grid => "grid",
        ViewMode::Columns => "columns",
    }
}

fn themed_icon(name: &str) -> gio::Icon {
    gio::ThemedIcon::new(name).upcast()
}

fn build_app_menu() -> gio::Menu {
    let menu = gio::Menu::new();

    let file = gio::Menu::new();
    file.append(Some(i18n::tr("new_tab")), Some("win.new-tab"));
    file.append(Some(i18n::tr("new_folder")), Some("win.new-folder"));
    file.append(Some(i18n::tr("new_file")), Some("win.new-file"));
    file.append(Some(i18n::tr("connect_server")), Some("win.connect-server"));
    menu.append_section(None, &file);

    let edit = gio::Menu::new();
    edit.append(Some(i18n::tr("undo")), Some("win.undo"));
    edit.append(Some(i18n::tr("redo")), Some("win.redo"));
    edit.append(Some(i18n::tr("select_all")), Some("win.select-all"));
    edit.append(Some(i18n::tr("paste")), Some("win.paste"));
    edit.append(Some(i18n::tr("copy_path")), Some("win.copy-path"));
    edit.append(Some(i18n::tr("batch_rename")), Some("win.batch-rename"));
    edit.append(Some(i18n::tr("copy_to")), Some("win.copy-to"));
    edit.append(Some(i18n::tr("move_to")), Some("win.move-to"));
    edit.append(Some(i18n::tr("compress")), Some("win.compress"));
    edit.append(Some(i18n::tr("select_invert")), Some("win.select-invert"));
    edit.append(Some(i18n::tr("select_pattern")), Some("win.select-pattern"));
    edit.append(Some(i18n::tr("tags_rating")), Some("win.tags"));
    edit.append(Some(i18n::tr("checksum")), Some("win.checksum"));
    edit.append(Some(i18n::tr("create_link")), Some("win.create-link"));
    edit.append(Some(i18n::tr("copy_name")), Some("win.copy-name"));
    edit.append(Some(i18n::tr("extract_here")), Some("win.extract"));
    menu.append_section(None, &edit);

    let sort = gio::Menu::new();
    sort.append(Some(i18n::tr("sort_name")), Some("win.sort-column::name"));
    sort.append(Some(i18n::tr("sort_size")), Some("win.sort-column::size"));
    sort.append(Some(i18n::tr("sort_type")), Some("win.sort-column::type"));
    sort.append(Some(i18n::tr("sort_modified")), Some("win.sort-column::modified"));
    sort.append(Some(i18n::tr("sort_reverse")), Some("win.sort-desc"));
    menu.append_submenu(Some(i18n::tr("sort_by")), &sort);

    let view = gio::Menu::new();
    let modes = gio::Menu::new();
    modes.append(Some(i18n::tr("view_list")), Some("win.view-mode::list"));
    modes.append(Some(i18n::tr("view_grid")), Some("win.view-mode::grid"));
    modes.append(Some(i18n::tr("view_columns")), Some("win.view-mode::columns"));
    view.append_submenu(Some(i18n::tr("view_toggle")), &modes);
    view.append(Some(i18n::tr("show_hidden")), Some("win.show-hidden"));
    view.append(Some(i18n::tr("toggle_preview")), Some("win.preview-pane"));
    view.append(Some(i18n::tr("sidebar_toggle")), Some("win.sidebar"));
    view.append(Some(i18n::tr("toggle_split")), Some("win.split"));
    view.append(Some(i18n::tr("col_permissions")), Some("win.show-permissions"));
    view.append(Some(i18n::tr("col_owner")), Some("win.show-owner"));
    view.append(Some(i18n::tr("col_tags")), Some("win.show-tags"));
    menu.append_section(None, &view);

    let extra = gio::Menu::new();
    extra.append(Some(i18n::tr("refresh")), Some("win.refresh"));
    extra.append(Some(i18n::tr("embedded_terminal")), Some("win.embedded-terminal"));
    extra.append(Some(i18n::tr("terminal_cd")), Some("win.terminal-cd"));
    extra.append(Some(i18n::tr("open_terminal")), Some("win.open-terminal"));
    extra.append(Some(i18n::tr("indexed_search")), Some("win.indexed-search"));
    extra.append(Some(i18n::tr("tagged_files")), Some("win.tagged-files"));
    menu.append_section(None, &extra);

    let help = gio::Menu::new();
    help.append(Some(i18n::tr("preferences")), Some("win.settings"));
    help.append(Some(i18n::tr("shortcuts")), Some("win.shortcuts"));
    help.append(Some(i18n::tr("about")), Some("win.about"));
    menu.append_section(None, &help);

    menu
}

impl AppState {
    pub fn new(application: &adw::Application) -> Rc<Self> {
        let cfg = Config::load();
        let init_sort = SortState {
            column: cfg.sort_column,
            desc: cfg.sort_desc,
            folders_first: cfg.folders_first,
        };
        let init_view = cfg.view;
        let init_hidden = cfg.show_hidden;
        let init_preview = cfg.preview;
        let init_sidebar = cfg.sidebar_visible;
        let init_folders_first = cfg.folders_first;
        let init_single_click = cfg.single_click;
        let init_search_subfolders = cfg.search_subfolders;
        let init_grid_icon_size = cfg.grid_icon_size;
        let init_bookmarks = cfg.bookmarks.clone();
        let win_w = cfg.window_width;
        let win_h = cfg.window_height;

        let state = Rc::new_cyclic(|weak: &std::rc::Weak<AppState>| {
            let window = adw::ApplicationWindow::new(application);
            window.set_default_size(win_w, win_h);
            window.set_title(Some("Parvaz"));
            window.add_css_class("parvaz-window");

            // ----- Header bar -------------------------------------------------
            let header = adw::HeaderBar::new();
            header.add_css_class("parvaz-headerbar");

            let sidebar_button = gtk::ToggleButton::new();
            sidebar_button.set_child(Some(&gtk::Image::from_icon_name("sidebar-show-symbolic")));
            sidebar_button.set_active(init_sidebar);
            sidebar_button.set_tooltip_text(Some(&format!("{} (F9)", i18n::tr("sidebar_toggle"))));
            sidebar_button.add_css_class("flat");
            sidebar_button.add_css_class("parvaz-header-btn");

            let new_tab_btn = gtk::Button::new();
            new_tab_btn.set_child(Some(&gtk::Image::from_icon_name("tab-new-symbolic")));
            new_tab_btn.set_tooltip_text(Some(&format!("{} (Ctrl+T)", i18n::tr("new_tab"))));
            new_tab_btn.add_css_class("flat");
            new_tab_btn.add_css_class("parvaz-header-btn");

            let menu_button = gtk::MenuButton::new();
            menu_button.set_icon_name("open-menu-symbolic");
            menu_button.set_primary(true);
            menu_button.set_tooltip_text(Some(i18n::tr("main_menu")));
            menu_button.add_css_class("flat");
            menu_button.add_css_class("parvaz-header-btn");
            let app_menu = build_app_menu();
            menu_button.set_menu_model(Some(&app_menu));

            header.pack_start(&sidebar_button);
            header.pack_start(&new_tab_btn);
            header.pack_end(&menu_button);

            // ----- Tabs -------------------------------------------------------
            let tab_view = adw::TabView::new();
            tab_view.set_hexpand(true);
            tab_view.set_vexpand(true);
            tab_view.set_shortcuts(adw::TabViewShortcuts::NONE);

            let tab_bar = adw::TabBar::new();
            tab_bar.set_view(Some(&tab_view));
            tab_bar.set_autohide(true);
            tab_bar.set_expand_tabs(true);
            tab_bar.add_css_class("parvaz-tabbar");

            // ----- Sidebar ----------------------------------------------------
            let sidebar = Sidebar::new(weak.clone(), init_bookmarks);
            let sidebar_revealer = gtk::Revealer::new();
            sidebar_revealer.set_transition_type(gtk::RevealerTransitionType::SlideRight);
            sidebar_revealer.set_transition_duration(180);
            sidebar_revealer.set_reveal_child(init_sidebar);
            sidebar_revealer.set_child(Some(&sidebar.widget));
            sidebar_revealer.set_vexpand(true);
            sidebar_revealer.set_hexpand(false);
            sidebar_revealer.set_valign(gtk::Align::Fill);

            let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            body.set_hexpand(true);
            body.set_vexpand(true);
            body.append(&sidebar_revealer);
            body.append(&tab_view);

            // ----- Window chrome ---------------------------------------------
            let toolbar = adw::ToolbarView::new();
            toolbar.add_top_bar(&header);
            toolbar.add_top_bar(&tab_bar);
            let terminal = crate::terminal::TerminalPanel::new();
            let root_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
            root_box.set_hexpand(true);
            root_box.set_vexpand(true);
            root_box.append(&body);
            root_box.append(&terminal.widget);
            toolbar.set_content(Some(&root_box));

            let toast_overlay = adw::ToastOverlay::new();
            toast_overlay.set_child(Some(&toolbar));
            window.set_content(Some(&toast_overlay));

            // ----- Signals ----------------------------------------------------
            {
                let weak = weak.clone();
                sidebar_button.connect_toggled(move |btn| {
                    if let Some(app) = weak.upgrade() {
                        if app.syncing.get() {
                            return;
                        }
                        app.set_sidebar_visible(btn.is_active());
                    }
                });
            }
            {
                let weak = weak.clone();
                new_tab_btn.connect_clicked(move |_| {
                    if let Some(app) = weak.upgrade() {
                        let loc = app.new_tab_location();
                        app.new_tab(loc);
                    }
                });
            }
            {
                let weak = weak.clone();
                tab_view.connect_selected_page_notify(move |_| {
                    if let Some(app) = weak.upgrade() {
                        app.on_tab_selected();
                    }
                });
            }
            {
                let weak = weak.clone();
                tab_view.connect_close_page(move |tv, page| {
                    if let Some(app) = weak.upgrade() {
                        app.on_close_page(tv, page);
                    } else {
                        tv.close_page_finish(page, true);
                    }
                    glib::Propagation::Stop
                });
            }
            {
                let weak = weak.clone();
                window.connect_close_request(move |win| {
                    if let Some(app) = weak.upgrade() {
                        app.save_state(win);
                    }
                    glib::Propagation::Proceed
                });
            }
            {
                let weak = weak.clone();
                let key = gtk::EventControllerKey::new();
                key.set_propagation_phase(gtk::PropagationPhase::Capture);
                key.connect_key_pressed(move |_, keyval, _, state| {
                    if let Some(app) = weak.upgrade() {
                        app.on_key_pressed(keyval, state)
                    } else {
                        glib::Propagation::Proceed
                    }
                });
                window.add_controller(key);
            }

            Self {
                window,
                header,
                toast_overlay,
                tab_view,
                sidebar,
                sidebar_revealer,
                sidebar_button,
                browsers: RefCell::new(HashMap::new()),
                closed_tabs: RefCell::new(Vec::new()),
                clip: RefCell::new(None),
                control: RefCell::new(None),
                config: RefCell::new(cfg),
                sort_state: Cell::new(init_sort),
                view_mode: Cell::new(init_view),
                show_hidden: Cell::new(init_hidden),
                preview_on: Cell::new(init_preview),
                sidebar_on: Cell::new(init_sidebar),
                folders_first: Cell::new(init_folders_first),
                single_click: Cell::new(init_single_click),
                search_subfolders: Cell::new(init_search_subfolders),
                grid_icon_size: Cell::new(init_grid_icon_size),
                prefs: RefCell::new(None),
                actions: RefCell::new(HashMap::new()),
                syncing: Cell::new(false),
                history: RefCell::new(crate::undo::History::default()),
                terminal,
            }
        });

        state.register_actions();
        state.sync_action_states();
        state
    }

    // ---------------------------------------------------------------------
    // Startup / tabs
    // ---------------------------------------------------------------------

    pub fn start(self: &Rc<Self>, initial: Option<&Path>) {
        // Restore the previous session's tabs unless an explicit path was
        // passed on the command line.
        let mut restored = false;
        if initial.is_none() {
            let (enabled, saved, active) = {
                let cfg = self.config.borrow();
                (cfg.restore_session, cfg.session_tabs.clone(), cfg.session_active)
            };
            if enabled && !saved.is_empty() {
                let mut added = 0u32;
                let mut target: Option<u32> = None;
                for (i, raw) in saved.iter().enumerate() {
                    let loc = if raw == "trash" {
                        Some(Location::Trash)
                    } else if raw == "computer" {
                        Some(Location::Computer)
                    } else if raw == "network" {
                        Some(Location::Network)
                    } else {
                        let p = PathBuf::from(raw);
                        if p.is_dir() {
                            Some(Location::Local(p))
                        } else {
                            None
                        }
                    };
                    if let Some(loc) = loc {
                        if i == active {
                            target = Some(added);
                        }
                        self.add_tab(loc, Vec::new());
                        added += 1;
                    }
                }
                if added > 0 {
                    let idx = target
                        .unwrap_or(active as u32)
                        .min(added - 1);
                    let page = self.tab_view.nth_page(idx as i32);
                    self.tab_view.set_selected_page(&page);
                    restored = true;
                }
            }
        }

        if !restored {
            let mut select: Vec<PathBuf> = Vec::new();
            let loc = match initial {
                Some(p) if p.is_dir() => Location::Local(p.to_path_buf()),
                Some(p) => {
                    if p.exists() {
                        select.push(p.to_path_buf());
                    }
                    match p.parent() {
                        Some(parent) if parent.is_dir() => Location::Local(parent.to_path_buf()),
                        _ => Location::Local(glib::home_dir()),
                    }
                }
                None => {
                    let last = self.config.borrow().last_dir.clone();
                    if last.is_dir() {
                        Location::Local(last)
                    } else {
                        Location::Local(glib::home_dir())
                    }
                }
            };
            self.add_tab(loc, select);
        }

        if let Some(display) = gdk::Display::default() {
            let clipboard = display.clipboard();
            let weak = Rc::downgrade(self);
            clipboard.connect_changed(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.refresh_clipboard();
                }
            });
        }
        self.refresh_clipboard();
        self.window.present();

        // Keep the compact column layout in sync with the window width.
        {
            let weak = Rc::downgrade(self);
            self.window.connect_realize(move |win| {
                if let Some(surface) = win.surface() {
                    let weak = weak.clone();
                    surface.connect_layout(move |_, _, _| {
                        if let Some(app) = weak.upgrade() {
                            app.update_all_compact();
                        }
                    });
                }
            });
        }
        {
            let weak = Rc::downgrade(self);
            glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
                if let Some(app) = weak.upgrade() {
                    app.update_all_compact();
                }
            });
        }
    }

    fn new_tab_location(&self) -> Location {
        if let Some(b) = self.active_browser() {
            if let Some(dir) = b.current_dir() {
                return Location::Local(dir);
            }
        }
        Location::Local(glib::home_dir())
    }

    pub fn add_tab(self: &Rc<Self>, loc: Location, select: Vec<PathBuf>) -> Rc<Browser> {
        let browser = Browser::new(self, loc.clone());
        let page = self.tab_view.append(&browser.root);
        browser.attach_page(page.clone());
        page.set_title(&browser.tab_title());
        page.set_tooltip(&browser.tab_tooltip());
        page.set_icon(Some(&themed_icon(browser.tab_icon_name())));

        let key = page.as_ptr() as usize;
        self.browsers.borrow_mut().insert(key, browser.clone());
        self.tab_view.set_selected_page(&page);
        browser.set_restore_selection(select);
        browser.start();
        self.on_tab_selected();
        browser
    }

    pub fn new_tab(self: &Rc<Self>, loc: Location) {
        self.add_tab(loc, Vec::new());
    }

    pub fn active_browser(&self) -> Option<Rc<Browser>> {
        let page = self.tab_view.selected_page()?;
        let key = page.as_ptr() as usize;
        self.browsers.borrow().get(&key).cloned()
    }

    /// Mark `b` as the panel the user is working in.
    pub fn set_control_browser(&self, b: Rc<Browser>) {
        *self.control.borrow_mut() = Some(Rc::downgrade(&b));
    }

    /// The browser the user is currently working in: the panel that most
    /// recently received a click or keyboard focus, as long as it lives inside
    /// the active tab. Falls back to the active tab's own browser.
    pub fn controlled_browser(&self) -> Option<Rc<Browser>> {
        let Some(active) = self.active_browser() else {
            return None;
        };
        let ctrl = self.control.borrow().as_ref().and_then(|w| w.upgrade());
        let Some(ctrl) = ctrl else {
            return Some(active);
        };
        // The controlled panel must be part of the active tab's widget tree
        // (the panel itself, or a companion panel inside it).
        let active_ptr = active.root.as_ptr() as usize;
        let mut cur: Option<gtk::Widget> = Some(ctrl.root.clone().upcast());
        while let Some(w) = cur {
            if w.as_ptr() as usize == active_ptr {
                return Some(ctrl);
            }
            cur = w.parent();
        }
        Some(active)
    }

    fn on_tab_selected(&self) {
        if let Some(browser) = self.active_browser() {
            self.header.set_title_widget(Some(&browser.header));
            let loc = browser.current_location();
            self.window
                .set_title(Some(&i18n::window_title(&browser.tab_title())));
            self.sidebar.sync(&loc);
            browser.sync_preview(self.preview_on.get());
        } else {
            self.header.set_title_widget(None::<&gtk::Widget>);
        }
        self.update_actions();
    }

    fn on_close_page(&self, tv: &adw::TabView, page: &adw::TabPage) {
        let key = page.as_ptr() as usize;
        let removed = self.browsers.borrow_mut().remove(&key);
        if let Some(browser) = removed {
            let loc = browser.current_location();
            let mut closed = self.closed_tabs.borrow_mut();
            closed.push(loc);
            if closed.len() > 24 {
                closed.remove(0);
            }
        }
        tv.close_page_finish(page, true);
        if self.browsers.borrow().is_empty() {
            self.window.close();
        } else {
            self.on_tab_selected();
        }
    }

    /// Called by a browser whenever its current location or tab metadata changes.
    pub fn on_browser_location_changed(&self, browser: &Browser) {
        let loc = browser.current_location();
        if let Some(page) = browser.tab_page() {
            page.set_title(&browser.tab_title());
            page.set_tooltip(&browser.tab_tooltip());
            page.set_icon(Some(&themed_icon(browser.tab_icon_name())));
        }
        let is_active = self
            .active_browser()
            .map(|active| Rc::as_ptr(&active) == browser as *const Browser)
            .unwrap_or(false);
        if is_active {
            self.window
                .set_title(Some(&i18n::window_title(&browser.tab_title())));
            self.sidebar.sync(&loc);
        }
        self.update_actions();
    }

    fn close_active_tab(&self) {
        if let Some(page) = self.tab_view.selected_page() {
            self.tab_view.close_page(&page);
        }
    }

    fn reopen_tab(self: &Rc<Self>) {
        let loc = self.closed_tabs.borrow_mut().pop();
        if let Some(loc) = loc {
            self.add_tab(loc, Vec::new());
        }
    }

    // ---------------------------------------------------------------------
    // App-wide settings (also mirrored as stateful actions)
    // ---------------------------------------------------------------------

    pub fn set_view_mode(&self, mode: ViewMode) {
        self.view_mode.set(mode);
        self.config.borrow_mut().view = mode;
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.set_view(mode);
        }
        self.set_action_state("win.view-mode", &view_key(mode).to_variant());
        self.persist_config();
    }

    pub fn toggle_view_mode(&self) {
        // The header button cycles between list and icon view; column view
        // is reached via the menu, Ctrl+3 or the preferences.
        let next = match self.view_mode.get() {
            ViewMode::Grid => ViewMode::List,
            _ => ViewMode::Grid,
        };
        self.set_view_mode(next);
    }

    pub fn set_sort(&self, sort: SortState) {
        self.sort_state.set(sort);
        {
            let mut cfg = self.config.borrow_mut();
            cfg.sort_column = sort.column;
            cfg.sort_desc = sort.desc;
            cfg.folders_first = sort.folders_first;
        }
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.set_sort(sort);
        }
        self.set_action_state("win.sort-column", &column_key(sort.column).to_variant());
        self.set_action_state("win.sort-desc", &sort.desc.to_variant());
        self.persist_config();
    }

    pub fn set_show_hidden(&self, on: bool) {
        self.show_hidden.set(on);
        self.config.borrow_mut().show_hidden = on;
        self.set_action_state("win.show-hidden", &on.to_variant());
        self.refresh_all_browsers();
        self.persist_config();
    }

    pub fn set_preview(&self, on: bool) {
        self.preview_on.set(on);
        self.config.borrow_mut().preview = on;
        self.set_action_state("win.preview-pane", &on.to_variant());
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in &list {
            b.sync_preview(on);
        }
        for b in &list {
            b.update_compact();
        }
        self.persist_config();
    }

    /// Refresh the compact (narrow) column layout of every tab.
    pub fn update_all_compact(&self) {
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.update_compact();
            if let Some(c) = b.companion() {
                c.update_compact();
            }
        }
    }

    pub fn set_sidebar_visible(&self, on: bool) {
        self.sidebar_on.set(on);
        self.config.borrow_mut().sidebar_visible = on;
        self.sidebar_revealer.set_reveal_child(on);
        self.syncing.set(true);
        self.sidebar_button.set_active(on);
        self.syncing.set(false);
        self.set_action_state("win.sidebar", &on.to_variant());
        self.update_all_compact();
        self.persist_config();
    }

    // ----- Extended preferences (settings window) ------------------------

    /// Save the in-memory config immediately, including the live window size.
    pub fn persist_config(&self) {
        let mut cfg = self.config.borrow_mut();
        let w = self.window.width();
        let h = self.window.height();
        if (520..=6000).contains(&w) {
            cfg.window_width = w;
        }
        if (360..=4000).contains(&h) {
            cfg.window_height = h;
        }
        cfg.save();
    }

    pub fn config_snapshot(&self) -> Config {
        self.config.borrow().clone()
    }

    pub fn set_folders_first(&self, on: bool) {
        self.folders_first.set(on);
        self.config.borrow_mut().folders_first = on;
        let cur = self.sort_state.get();
        self.set_sort(SortState {
            column: cur.column,
            desc: cur.desc,
            folders_first: on,
        });
    }

    pub fn set_single_click(&self, on: bool) {
        self.single_click.set(on);
        self.config.borrow_mut().single_click = on;
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.set_single_click(on);
        }
        self.persist_config();
    }

    pub fn set_confirm_trash(&self, on: bool) {
        self.config.borrow_mut().confirm_trash = on;
        self.persist_config();
    }

    pub fn set_restore_session(&self, on: bool) {
        self.config.borrow_mut().restore_session = on;
        self.persist_config();
    }

    pub fn set_grid_icon_size(&self, size: i32) {
        let size = size.clamp(32, 96);
        if self.grid_icon_size.replace(size) == size {
            return;
        }
        self.config.borrow_mut().grid_icon_size = size;
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.reload();
        }
        self.persist_config();
    }

    pub fn set_search_subfolders(&self, on: bool) {
        self.search_subfolders.set(on);
        self.config.borrow_mut().search_subfolders = on;
        self.persist_config();
    }

    pub fn set_theme_mode(&self, mode: &str) {
        let theme_mode = theme::ThemeMode::from_pref(mode);
        self.config.borrow_mut().theme_mode = theme_mode.pref().to_string();
        theme::set_active_mode(theme_mode);
        self.persist_config();
    }

    pub fn set_language_choice(&self, choice: &str) {
        let value = if choice == "fa" || choice == "en" { choice } else { "system" };
        self.config.borrow_mut().language = value.to_string();
        self.persist_config();
        self.toast(i18n::tr("pref_lang_restart_toast"));
    }

    pub fn set_terminal_command(&self, cmd: &str) {
        self.config.borrow_mut().terminal = cmd.trim().to_string();
        self.persist_config();
    }

    pub fn is_bookmarked(&self, path: &Path) -> bool {
        self.config.borrow().bookmarks.iter().any(|p| p == path)
    }

    pub fn pinned_folders(&self) -> Vec<PathBuf> {
        self.config.borrow().bookmarks.clone()
    }

    pub fn add_bookmark(&self, path: PathBuf) {
        if !path.is_dir() {
            return;
        }
        let added = {
            let mut cfg = self.config.borrow_mut();
            if cfg.bookmarks.iter().any(|p| p == &path) {
                false
            } else {
                cfg.bookmarks.push(path);
                true
            }
        };
        if added {
            let list = self.config.borrow().bookmarks.clone();
            self.sidebar.set_bookmarks(list);
            self.persist_config();
            self.toast(i18n::tr("bookmark_added"));
        }
    }

    pub fn remove_bookmark(&self, path: &Path) {
        let removed = {
            let mut cfg = self.config.borrow_mut();
            let before = cfg.bookmarks.len();
            cfg.bookmarks.retain(|p| p != path);
            cfg.bookmarks.len() != before
        };
        if removed {
            let list = self.config.borrow().bookmarks.clone();
            self.sidebar.set_bookmarks(list);
            self.persist_config();
            self.toast(i18n::tr("bookmark_removed"));
        }
    }

    pub fn clear_bookmarks(&self) {
        let had = {
            let mut cfg = self.config.borrow_mut();
            let had = !cfg.bookmarks.is_empty();
            cfg.bookmarks.clear();
            had
        };
        if had {
            self.sidebar.set_bookmarks(Vec::new());
            self.persist_config();
            self.toast(i18n::tr("bookmarks_cleared"));
        }
    }

    pub fn refresh_all_browsers(&self) {
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.reload_related();
        }
    }

    /// Redraw any open "This PC" overviews after devices/mounts changed.
    pub fn refresh_overviews(&self) {
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.refresh_overview();
        }
    }

    pub fn navigate_active(&self, loc: Location) {
        if let Some(b) = self.controlled_browser() {
            b.navigate(loc, true);
        }
    }

    /// A mount disappeared (unmounted, ejected or unplugged). Any tab still
    /// browsing inside its old mount point is sent back to Home instead of
    /// being left on a stale I/O error page.
    pub fn leave_unmounted_mount(&self, root: &Path) {
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        let home = glib::home_dir();
        for b in list {
            for panel in std::iter::once(b.clone()).chain(b.companion()) {
                if let Some(dir) = panel.current_dir() {
                    if dir.starts_with(root) {
                        panel.navigate(Location::Local(home.clone()), true);
                    }
                }
            }
        }
    }

    /// Refresh all tabs after a filesystem change made by the user (paste,
    /// rename, delete, ...). The active tab reloads and selects `select`.
    pub fn after_fs_change(self: &Rc<Self>, select: Option<PathBuf>) {
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        let active = self.active_browser();
        let active_ptr = active.as_ref().map(|b| Rc::as_ptr(b));
        if let Some(b) = &active {
            b.refresh_with_selection(select);
        }
        for b in list {
            if Some(Rc::as_ptr(&b)) == active_ptr {
                continue;
            }
            b.reload();
        }
        self.update_actions();
    }

    /// Re-apply cut indicators in all tabs after the clipboard changed.
    pub fn refresh_clip_views(&self) {
        let list: Vec<Rc<Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in list {
            b.rebind_views();
        }
    }

    fn save_state(&self, win: &adw::ApplicationWindow) {
        // Snapshot the open tabs (with their locations) for "restore session".
        let mut session_tabs: Vec<String> = Vec::new();
        let mut session_active = 0usize;
        let selected = self.tab_view.selected_page();
        let browsers = self.browsers.borrow();
        let n = self.tab_view.n_pages();
        for i in 0..n {
            let page = self.tab_view.nth_page(i);
            let key = page.as_ptr() as usize;
            let Some(browser) = browsers.get(&key) else { continue };
            let raw = match browser.current_location() {
                Location::Trash => "trash".to_string(),
                Location::Computer => "computer".to_string(),
                Location::Network => "network".to_string(),
                Location::Local(p) => p.to_string_lossy().to_string(),
            };
            if selected.as_ref().map(|s| s.as_ptr()) == Some(page.as_ptr()) {
                session_active = session_tabs.len();
            }
            session_tabs.push(raw);
        }
        drop(browsers);

        let mut cfg = self.config.borrow_mut();
        let w = win.width();
        let h = win.height();
        if (520..=6000).contains(&w) {
            cfg.window_width = w;
        }
        if (360..=4000).contains(&h) {
            cfg.window_height = h;
        }
        cfg.view = self.view_mode.get();
        cfg.show_hidden = self.show_hidden.get();
        cfg.preview = self.preview_on.get();
        cfg.sidebar_visible = self.sidebar_on.get();
        let sort = self.sort_state.get();
        cfg.sort_column = sort.column;
        cfg.sort_desc = sort.desc;
        cfg.folders_first = sort.folders_first;
        cfg.single_click = self.single_click.get();
        cfg.grid_icon_size = self.grid_icon_size.get();
        cfg.search_subfolders = self.search_subfolders.get();
        if !session_tabs.is_empty() {
            cfg.session_tabs = session_tabs;
            cfg.session_active = session_active;
        }
        if let Some(b) = self.active_browser() {
            if let Some(dir) = b.current_dir() {
                cfg.last_dir = dir;
            }
        }
        cfg.save();
    }

    // ---------------------------------------------------------------------
    // Toasts / launching external programs
    // ---------------------------------------------------------------------

    pub fn record_undo(&self, entry: crate::undo::UndoEntry) {
        self.history.borrow_mut().record(entry);
        self.update_undo_actions();
    }

    fn update_undo_actions(&self) {
        let history = self.history.borrow();
        let actions = self.actions.borrow();
        if let Some(a) = actions.get("win.undo") {
            a.set_enabled(history.can_undo());
        }
        if let Some(a) = actions.get("win.redo") {
            a.set_enabled(history.can_redo());
        }
    }

    /// Undo (`undoing`) or redo the most recent recorded file operation.
    pub fn undo_or_redo(self: &Rc<Self>, undoing: bool) {
        let entry = {
            let mut h = self.history.borrow_mut();
            if undoing { h.pop_undo() } else { h.pop_redo() }
        };
        let Some(entry) = entry else {
            self.toast(i18n::tr(if undoing { "nothing_to_undo" } else { "nothing_to_redo" }));
            return;
        };
        let result = crate::undo::apply(&entry, undoing);
        if let Some(inverse) = result.inverse {
            let mut h = self.history.borrow_mut();
            if undoing {
                h.push_redo(inverse);
            } else {
                h.push_undo(inverse);
            }
        } else {
            // Nothing could be reversed; keep the entry so the user can retry
            // after fixing the cause (for example restoring a missing folder).
            let mut h = self.history.borrow_mut();
            if undoing {
                h.push_undo(entry);
            } else {
                h.push_redo(entry);
            }
        }
        if !result.errors.is_empty() {
            dialogs::error(
                &self.window,
                i18n::tr(if undoing { "undo_failed" } else { "redo_failed" }),
                &result.errors.join("\n"),
            );
        } else {
            self.toast(i18n::tr(if undoing { "undone" } else { "redone" }));
        }
        if let Some(select) = result.select.clone() {
            if let Some(b) = self.controlled_browser() {
                if let Some(parent) = select.parent() {
                    if !b.is_trash() && b.current_dir().as_deref() != Some(parent) && parent.is_dir() {
                        b.navigate(Location::Local(parent.to_path_buf()), true);
                    }
                }
            }
            self.after_fs_change(Some(select));
        } else {
            self.after_fs_change(None);
        }
        self.update_undo_actions();
    }

    pub fn toast(&self, msg: &str) {
        if msg.is_empty() {
            return;
        }
        let toast = adw::Toast::new(msg);
        // AdwToast::set_timeout takes seconds (not milliseconds).
        toast.set_timeout(if msg.chars().count() > 56 { 5 } else { 3 });
        self.toast_overlay.add_toast(toast);
    }

    pub fn launch_path(&self, path: &Path) {
        let uri = gio::File::for_path(path).uri();
        if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
            self.toast(&format!("{}: {}", i18n::tr("error"), e));
        }
    }

    /// Show the application chooser for `paths` and launch the chosen app,
    /// optionally making it the default for the file's content type.
    pub fn open_with(self: &Rc<Self>, paths: &[PathBuf]) {
        let Some(first) = paths.first() else { return };
        let content_type = crate::openwith::content_type_for(first);
        let apps = crate::openwith::applications_for(&content_type);
        if apps.is_empty() {
            self.toast(i18n::tr("open_with_no_apps"));
            return;
        }
        let default_app = gio::AppInfo::default_for_type(&content_type, false);
        let file_label = if paths.len() == 1 {
            first
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| first.to_string_lossy().to_string())
        } else {
            i18n::n_items(paths.len())
        };
        let weak = Rc::downgrade(self);
        let paths = paths.to_vec();
        let content_type_for_cb = content_type.clone();
        dialogs::open_with(
            &self.window,
            &file_label,
            apps,
            default_app.as_ref(),
            move |app_info, remember| {
                let Some(this) = weak.upgrade() else { return };
                if remember {
                    if let Err(e) = app_info.set_as_default_for_type(&content_type_for_cb) {
                        this.toast(&format!(
                            "{}: {}",
                            i18n::tr("open_with_default_failed"),
                            e
                        ));
                    }
                }
                if let Err(e) = crate::openwith::launch(&app_info, &paths) {
                    this.toast(&format!("{}: {}", i18n::tr("open_with_failed"), e));
                }
            },
        );
    }

    pub fn open_terminal(&self, dir: &Path) {
        let dir_str = dir.to_string_lossy().to_string();
        // PARVAZ_TERMINAL wins, then the command configured in Preferences.
        let env_term = std::env::var("PARVAZ_TERMINAL").ok();
        let custom = env_term
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let t = self.config.borrow().terminal.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            });
        if let Some(term) = custom {
            // `{dir}` (or `%d`) is replaced with the current folder; otherwise
            // the terminal inherits the working directory.
            let quoted = shell_quote(&dir_str);
            let cmd = if term.contains("{dir}") {
                term.replace("{dir}", &quoted)
            } else if term.contains("%d") {
                term.replace("%d", &quoted)
            } else {
                format!("exec {term}")
            };
            match std::process::Command::new("sh")
                .arg("-c")
                .arg(cmd)
                .current_dir(dir)
                .spawn()
            {
                Ok(_) => return,
                Err(e) => {
                    self.toast(&format!("{}: {}", i18n::tr("error"), e));
                    return;
                }
            }
        }
        let candidates: [(&str, Vec<String>); 7] = [
            ("kitty", vec!["--directory".into(), dir_str.clone()]),
            ("alacritty", vec!["--working-directory".into(), dir_str.clone()]),
            ("foot", vec![format!("--working-directory={dir_str}")]),
            ("wezterm", vec!["start".into(), "--cwd".into(), dir_str.clone()]),
            ("konsole", vec!["--workdir".into(), dir_str.clone()]),
            ("gnome-terminal", vec![format!("--working-directory={dir_str}")]),
            ("xterm", vec![]),
        ];
        for (prog, args) in &candidates {
            if glib::find_program_in_path(prog).is_some() {
                match std::process::Command::new(prog)
                    .args(args)
                    .current_dir(dir)
                    .spawn()
                {
                    Ok(_) => return,
                    Err(e) => {
                        self.toast(&format!("{}: {}", i18n::tr("error"), e));
                        return;
                    }
                }
            }
        }
        self.toast(i18n::tr("no_terminal"));
    }

    // ---------------------------------------------------------------------
    // Clipboard
    // ---------------------------------------------------------------------

    fn refresh_clipboard(self: &Rc<Self>) {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let clipboard = display.clipboard();
        let weak = Rc::downgrade(self);
        clipboard.read_text_async(None::<&gio::Cancellable>, move |res| {
            if let Some(app) = weak.upgrade() {
                let parsed = match res {
                    Ok(Some(text)) => parse_clip_payload(&text),
                    _ => None,
                };
                *app.clip.borrow_mut() = parsed;
                app.refresh_clip_views();
                app.update_actions();
            }
        });
    }

    pub fn set_clip_paths(&self, paths: &[PathBuf], cut: bool) {
        if paths.is_empty() {
            return;
        }
        let mut payload = String::from(if cut { "cut" } else { "copy" });
        for p in paths {
            payload.push('\n');
            payload.push_str(&gio::File::for_path(p).uri());
        }
        *self.clip.borrow_mut() = Some(Clip {
            paths: paths.to_vec(),
            cut,
        });
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(&payload);
        }
        self.refresh_clip_views();
        self.update_actions();
    }

    pub fn copy_text(&self, text: &str) {
        *self.clip.borrow_mut() = None;
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(text);
        }
        self.refresh_clip_views();
        self.update_actions();
    }

    pub fn clear_clip(&self) {
        *self.clip.borrow_mut() = None;
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text("");
        }
        self.refresh_clip_views();
        self.update_actions();
    }

    pub fn clip(&self) -> Option<Clip> {
        self.clip.borrow().clone()
    }

    // ---------------------------------------------------------------------
    // Actions
    // ---------------------------------------------------------------------

    fn set_action_state(&self, name: &str, value: &glib::Variant) {
        if let Some(action) = self.actions.borrow().get(name) {
            action.set_state(value);
        }
    }

    fn sync_action_states(&self) {
        self.set_action_state("win.show-hidden", &self.show_hidden.get().to_variant());
        self.set_action_state("win.preview-pane", &self.preview_on.get().to_variant());
        self.set_action_state("win.sidebar", &self.sidebar_on.get().to_variant());
        let sort = self.sort_state.get();
        self.set_action_state("win.sort-column", &column_key(sort.column).to_variant());
        self.set_action_state("win.sort-desc", &sort.desc.to_variant());
        self.set_action_state("win.view-mode", &view_key(self.view_mode.get()).to_variant());
    }

    fn add_simple<F>(self: &Rc<Self>, name: &'static str, f: F)
    where
        F: Fn(&Rc<AppState>) + 'static,
    {
        let action = gio::SimpleAction::new(register_action_name(name), None);
        let weak = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if std::env::var_os("PARVAZ_DEBUG_ACTIONS").is_some() {
                eprintln!("ACTION {name}");
            }
            if let Some(app) = weak.upgrade() {
                f(&app);
            }
        });
        self.window.add_action(&action);
        self.actions.borrow_mut().insert(name, action);
    }

    fn add_bool<F>(self: &Rc<Self>, name: &'static str, initial: bool, apply: F)
    where
        F: Fn(&Rc<AppState>, bool) + 'static,
    {
        let action = gio::SimpleAction::new_stateful(register_action_name(name), None, &initial.to_variant());
        let weak = Rc::downgrade(self);
        action.connect_change_state(move |action, value| {
            let Some(value) = value.and_then(|v| v.get::<bool>()) else {
                return;
            };
            if std::env::var_os("PARVAZ_DEBUG_ACTIONS").is_some() {
                eprintln!("ACTION {name} -> {value}");
            }
            if let Some(app) = weak.upgrade() {
                apply(&app, value);
                action.set_state(&value.to_variant());
            }
        });
        self.window.add_action(&action);
        self.actions.borrow_mut().insert(name, action);
    }

    fn add_string<F>(self: &Rc<Self>, name: &'static str, initial: &str, apply: F)
    where
        F: Fn(&Rc<AppState>, &str) + 'static,
    {
        let action = gio::SimpleAction::new_stateful(
            register_action_name(name),
            Some(glib::VariantTy::STRING),
            &initial.to_variant(),
        );
        let weak = Rc::downgrade(self);
        action.connect_change_state(move |action, value| {
            let Some(value) = value.and_then(|v| v.str()).map(|s| s.to_string()) else {
                return;
            };
            if std::env::var_os("PARVAZ_DEBUG_ACTIONS").is_some() {
                eprintln!("ACTION {name} -> {value}");
            }
            if let Some(app) = weak.upgrade() {
                apply(&app, &value);
                action.set_state(&value.to_variant());
            }
        });
        self.window.add_action(&action);
        self.actions.borrow_mut().insert(name, action);
    }

    fn register_actions(self: &Rc<Self>) {
        // --- tabs ---
        self.add_simple("win.new-tab", |app| {
            let loc = app.new_tab_location();
            app.new_tab(loc);
        });
        self.add_simple("win.close-tab", |app| app.close_active_tab());
        self.add_simple("win.reopen-tab", |app| app.reopen_tab());
        self.add_simple("win.next-tab", |app| app.cycle_tab(1));
        self.add_simple("win.prev-tab", |app| app.cycle_tab(-1));
        self.add_simple("win.quit", |app| app.window.close());

        // --- navigation / view ---
        self.add_simple("win.location", |app| {
            if let Some(b) = app.controlled_browser() {
                b.start_location_edit(None);
            }
        });
        self.add_simple("win.search", |app| {
            if let Some(b) = app.controlled_browser() {
                b.toggle_search_focus();
            }
        });
        self.add_simple("win.back", |app| {
            if let Some(b) = app.controlled_browser() {
                b.go_back();
            }
        });
        self.add_simple("win.forward", |app| {
            if let Some(b) = app.controlled_browser() {
                b.go_forward();
            }
        });
        self.add_simple("win.up", |app| {
            if let Some(b) = app.controlled_browser() {
                b.go_up();
            }
        });
        self.add_simple("win.refresh", |app| {
            if let Some(b) = app.controlled_browser() {
                b.reload();
            }
        });
        self.add_simple("win.select-all", |app| {
            if let Some(b) = app.controlled_browser() {
                b.select_all();
            }
        });

        self.add_bool("win.show-hidden", self.show_hidden.get(), |app, v| {
            app.set_show_hidden(v)
        });
        self.add_bool("win.preview-pane", self.preview_on.get(), |app, v| {
            app.set_preview(v)
        });
        self.add_bool("win.sidebar", self.sidebar_on.get(), |app, v| {
            app.set_sidebar_visible(v)
        });
        self.add_bool("win.sort-desc", self.sort_state.get().desc, |app, v| {
            let cur = app.sort_state.get();
            app.set_sort(SortState {
                column: cur.column,
                desc: v,
                folders_first: cur.folders_first,
            });
        });
        self.add_string(
            "win.sort-column",
            column_key(self.sort_state.get().column),
            |app, s| {
                let cur = app.sort_state.get();
                app.set_sort(SortState {
                    column: column_from_key(s),
                    desc: cur.desc,
                    folders_first: cur.folders_first,
                });
            },
        );
        self.add_string("win.view-mode", view_key(self.view_mode.get()), |app, s| {
            app.set_view_mode(match s {
                "grid" => ViewMode::Grid,
                "columns" => ViewMode::Columns,
                _ => ViewMode::List,
            });
        });
        self.add_bool("win.split", false, |app, v| {
            if let Some(b) = app.controlled_browser() {
                b.set_split(v);
            }
        });

        // --- file operations ---
        self.add_simple("win.open", |app| {
            if let Some(b) = app.controlled_browser() {
                b.open_selected(false);
            }
        });
        self.add_simple("win.open-with", |app| {
            if let Some(b) = app.controlled_browser() {
                b.open_with_selected();
            }
        });
        self.add_simple("win.open-tab", |app| {
            if let Some(b) = app.controlled_browser() {
                b.open_selected(true);
            }
        });
        self.add_simple("win.open-terminal", |app| {
            if let Some(b) = app.controlled_browser() {
                if let Some(dir) = b.current_dir() {
                    app.open_terminal(&dir);
                }
            }
        });
        self.add_simple("win.copy", |app| {
            if let Some(b) = app.controlled_browser() {
                b.copy_selection(false);
            }
        });
        self.add_simple("win.cut", |app| {
            if let Some(b) = app.controlled_browser() {
                b.copy_selection(true);
            }
        });
        self.add_simple("win.undo", |app| app.undo_or_redo(true));
        self.add_simple("win.redo", |app| app.undo_or_redo(false));
        self.update_undo_actions();
        self.add_simple("win.paste", |app| {
            if let Some(b) = app.controlled_browser() {
                b.paste_clipboard();
            }
        });
        self.add_simple("win.copy-path", |app| {
            if let Some(b) = app.controlled_browser() {
                b.copy_paths();
            }
        });
        self.add_simple("win.duplicate", |app| {
            if let Some(b) = app.controlled_browser() {
                b.duplicate_selected();
            }
        });
        self.add_simple("win.rename", |app| {
            if let Some(b) = app.controlled_browser() {
                b.rename_selected();
            }
        });
        self.add_simple("win.batch-rename", |app| {
            if let Some(b) = app.controlled_browser() {
                b.batch_rename();
            }
        });
        self.add_simple("win.copy-to", |app| {
            if let Some(b) = app.controlled_browser() {
                b.copy_to(false);
            }
        });
        self.add_simple("win.move-to", |app| {
            if let Some(b) = app.controlled_browser() {
                b.copy_to(true);
            }
        });
        self.add_simple("win.trash", |app| {
            if let Some(b) = app.controlled_browser() {
                b.trash_selected();
            }
        });
        self.add_simple("win.delete", |app| {
            if let Some(b) = app.controlled_browser() {
                b.delete_selected();
            }
        });
        self.add_simple("win.restore", |app| {
            if let Some(b) = app.controlled_browser() {
                b.restore_selected();
            }
        });
        self.add_simple("win.empty-trash", |app| {
            if let Some(b) = app.controlled_browser() {
                b.empty_trash();
            }
        });
        self.add_simple("win.compress", |app| {
            if let Some(b) = app.controlled_browser() {
                b.compress_selected();
            }
        });
        self.add_simple("win.extract", |app| {
            if let Some(b) = app.controlled_browser() {
                b.extract_selected();
            }
        });
        self.add_simple("win.new-folder", |app| {
            if let Some(b) = app.controlled_browser() {
                b.new_folder();
            }
        });
        self.add_simple("win.new-file", |app| {
            if let Some(b) = app.controlled_browser() {
                b.new_file();
            }
        });
        self.add_simple("win.properties", |app| {
            if let Some(b) = app.controlled_browser() {
                b.show_properties();
            }
        });
        self.add_simple("win.go-home", |app| {
            app.navigate_active(Location::Local(glib::home_dir()));
        });
        self.add_simple("win.connect-server", |app| {
            crate::network::show_connect_dialog(app, None);
        });

        // --- help / settings ---
        self.add_simple("win.settings", |app| {
            prefs::Preferences::show(app);
        });
        self.add_simple("win.shortcuts", |app| {
            dialogs::show_shortcuts(&app.window);
        });
        self.add_simple("win.about", |app| {
            dialogs::show_about(&app.window);
        });

        // --- new tools ---
        self.add_simple("win.embedded-terminal", |app| app.toggle_terminal());
        self.add_simple("win.terminal-cd", |app| {
            if let Some(dir) = app.controlled_browser().and_then(|b| b.current_dir()) {
                if !app.terminal.is_visible() {
                    app.terminal.show(&dir);
                } else {
                    app.terminal.cd(&dir);
                }
            }
        });
        self.add_bool("win.show-permissions", false, |app, v| app.set_detail_column(0, v));
        self.add_bool("win.show-owner", false, |app, v| app.set_detail_column(1, v));
        self.add_bool("win.show-tags", false, |app, v| app.set_detail_column(2, v));
        self.add_simple("win.select-invert", |app| {
            if let Some(b) = app.controlled_browser() {
                b.invert_selection();
            }
        });
        self.add_simple("win.select-pattern", |app| app.select_pattern_dialog());
        self.add_simple("win.tags", |app| app.tags_dialog());
        self.add_simple("win.checksum", |app| app.checksum_dialog());
        self.add_simple("win.create-link", |app| app.create_links());
        self.add_simple("win.copy-name", |app| app.copy_names());
        self.add_simple("win.indexed-search", |app| app.indexed_search_dialog());
        self.add_simple("win.tagged-files", |app| app.tagged_files_dialog());
    }

    fn cycle_tab(&self, delta: i32) {
        let n = self.tab_view.n_pages();
        if n <= 1 {
            return;
        }
        let cur = self
            .tab_view
            .selected_page()
            .map(|p| self.tab_view.page_position(&p))
            .unwrap_or(0);
        let next = (cur + delta).rem_euclid(n);
        let page = self.tab_view.nth_page(next);
        self.tab_view.set_selected_page(&page);
    }

    /// Enable/disable menu entries and shortcuts depending on the active tab.
    pub fn update_actions(&self) {
        let Some(b) = self.controlled_browser() else {
            for (name, action) in self.actions.borrow().iter() {
                match *name {
                    "win.new-tab"
                    | "win.close-tab"
                    | "win.quit"
                    | "win.connect-server"
                    | "win.settings"
                    | "win.shortcuts"
                    | "win.about"
                    | "win.undo"
                    | "win.redo" => {}
                    _ => action.set_enabled(false),
                }
            }
            return;
        };
        let trash = b.is_trash();
        let computer = b.is_computer();
        let overview = computer || b.is_network();
        let selected = b.selected();
        let n = selected.len();
        let any_file = selected.iter().any(|d| !d.is_dir);
        let visible = b.visible_count();
        let has_clip = self.clip.borrow().is_some();
        let has_closed = !self.closed_tabs.borrow().is_empty();

        let actions = self.actions.borrow();
        let set = |name: &str, on: bool| {
            if let Some(a) = actions.get(name) {
                a.set_enabled(on);
            }
        };
        set("win.new-tab", true);
        set("win.close-tab", true);
        set("win.reopen-tab", has_closed);
        set("win.next-tab", true);
        set("win.prev-tab", true);
        set("win.quit", true);
        set("win.location", true);
        set("win.search", !overview);
        set("win.back", b.can_go_back());
        set("win.forward", b.can_go_forward());
        set("win.up", !trash && !overview);
        set("win.refresh", true);
        set("win.select-all", visible > 0);
        set("win.show-hidden", true);
        set("win.preview-pane", true);
        set("win.sidebar", true);
        set("win.sort-desc", true);
        set("win.sort-column", true);
        set("win.view-mode", true);
        set("win.split", true);
        set("win.properties", n > 0);
        set("win.go-home", true);
        set("win.settings", true);
        set("win.shortcuts", true);
        set("win.about", true);
        set("win.connect-server", true);

        set("win.open", !trash && n > 0);
        set("win.open-with", !trash && any_file);
        set("win.open-tab", !trash && n > 0);
        set("win.open-terminal", !trash && !overview);
        set("win.copy", !trash && n > 0);
        set("win.cut", !trash && n > 0);
        set("win.paste", !trash && !overview && has_clip);
        set("win.copy-path", n > 0);
        set("win.duplicate", !trash && n > 0);
        set("win.rename", !trash && n == 1);
        set("win.batch-rename", !trash && n > 1);
        set("win.copy-to", !trash && n > 0);
        set("win.move-to", !trash && n > 0);
        set("win.trash", !trash && n > 0);
        set("win.delete", n > 0);
        set("win.restore", trash && n > 0);
        set("win.empty-trash", trash);
        set("win.new-folder", !trash && !overview);
        set("win.compress", !trash && n > 0);
        set("win.embedded-terminal", true);
        set("win.terminal-cd", !trash && !overview);
        set("win.show-permissions", true);
        set("win.show-owner", true);
        set("win.show-tags", true);
        set("win.select-invert", visible > 0);
        set("win.select-pattern", visible > 0);
        set("win.tags", n > 0);
        set("win.checksum", n > 0);
        set("win.create-link", !trash && n > 0);
        set("win.copy-name", n > 0);
        set("win.indexed-search", true);
        set("win.tagged-files", true);
        set(
            "win.extract",
            !trash
                && b.selected()
                    .iter()
                    .any(|d| !d.is_dir && crate::archive::kind_of(&d.name).is_some()),
        );
        set("win.new-file", !trash && !overview);
        // The split-view checkmark follows the controlled panel.
        self.set_action_state("win.split", &b.is_split().to_variant());
    }

    // ---------------------------------------------------------------------
    // Keyboard handling (type-ahead, Enter, Escape)
    // ---------------------------------------------------------------------

    fn on_key_pressed(&self, keyval: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        // Keys typed into the embedded terminal go to the shell, except F4
        // which hides the panel again.
        if self.terminal.wants_keys(focus.as_ref()) {
            if keyval == gdk::Key::F4 {
                self.toggle_terminal();
                return glib::Propagation::Stop;
            }
            if self.terminal.handle_key(keyval, state) {
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        if keyval == gdk::Key::F4 && !state.contains(gdk::ModifierType::SHIFT_MASK) {
            self.toggle_terminal();
            return glib::Propagation::Stop;
        }
        // Follow keyboard focus into the panel the user is working in, so
        // type-ahead / Enter / Escape act on the focused split panel.
        if let Some(b) = browser_under(focus.as_ref()) {
            self.set_control_browser(b);
        }
        let mut editable = false;
        let mut cur = focus;
        while let Some(w) = cur {
            if w.is_mapped() && (w.is::<gtk::Editable>() || w.is::<gtk::Text>()) {
                editable = true;
                break;
            }
            cur = w.parent();
        }
        if editable {
            return glib::Propagation::Proceed;
        }
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let alt = state.contains(gdk::ModifierType::ALT_MASK);
        let sup = state.contains(gdk::ModifierType::SUPER_MASK);

        if keyval == gdk::Key::Escape {
            if let Some(b) = self.controlled_browser() {
                if b.handle_escape() {
                    return glib::Propagation::Stop;
                }
            }
            return glib::Propagation::Proceed;
        }

        if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
            if !alt && !sup {
                if let Some(b) = self.controlled_browser() {
                    b.open_selected(ctrl);
                }
                return glib::Propagation::Stop;
            }
        }

        if ctrl || alt || sup {
            return glib::Propagation::Proceed;
        }

        if let Some(ch) = keyval.to_unicode() {
            if ch.is_control() || ch == ' ' {
                return glib::Propagation::Proceed;
            }
            if ch == '/' {
                if let Some(b) = self.controlled_browser() {
                    b.start_location_edit(Some("/"));
                }
                return glib::Propagation::Stop;
            }
            if ch == '~' {
                if let Some(b) = self.controlled_browser() {
                    b.start_location_edit(Some("~/"));
                }
                return glib::Propagation::Stop;
            }
            if let Some(b) = self.controlled_browser() {
                b.type_ahead(ch);
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    }

    // ---------------------------------------------------------------------
    // Embedded terminal and extra tools
    // ---------------------------------------------------------------------

    fn toggle_terminal(&self) {
        if self.terminal.is_visible() {
            self.terminal.hide();
            if let Some(b) = self.controlled_browser() {
                b.root_grab_focus();
            }
        } else {
            let dir = self
                .controlled_browser()
                .and_then(|b| b.current_dir())
                .unwrap_or_else(glib::home_dir);
            self.terminal.show(&dir);
        }
    }

    fn set_detail_column(self: &Rc<Self>, which: u8, on: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        match which {
            0 => crate::browser::SHOW_PERMS.store(on, Relaxed),
            1 => crate::browser::SHOW_OWNER.store(on, Relaxed),
            _ => crate::browser::SHOW_TAGS.store(on, Relaxed),
        }
        let browsers: Vec<Rc<crate::browser::Browser>> = self.browsers.borrow().values().cloned().collect();
        for b in browsers {
            b.reload_columns();
            if let Some(c) = b.companion() {
                c.reload_columns();
            }
        }
    }

    fn select_pattern_dialog(self: &Rc<Self>) {
        let Some(b) = self.controlled_browser() else { return };
        let weak = Rc::downgrade(self);
        dialogs::prompt_text(
            &self.window,
            i18n::tr("select_pattern"),
            i18n::tr("select_pattern_hint"),
            "*.txt",
            i18n::tr("select"),
            move |pattern| {
                let Some(app) = weak.upgrade() else { return };
                let n = b.select_pattern(pattern.trim());
                app.toast(&i18n::selected_count(n));
            },
        );
    }

    fn tags_dialog(self: &Rc<Self>) {
        let Some(b) = self.controlled_browser() else { return };
        let sel = b.selected();
        if sel.is_empty() {
            self.toast(i18n::tr("select_first"));
            return;
        }
        let paths: Vec<PathBuf> = sel.iter().map(|d| d.path.clone()).collect();
        let current = crate::tags::get(&paths[0]);
        let weak = Rc::downgrade(self);
        let browser = b.clone();
        dialogs::tags_dialog(
            &self.window,
            &current.tags.join("، "),
            current.rating,
            &crate::tags::all_tags(),
            move |tags, rating| {
                let meta = crate::tags::Meta {
                    tags: crate::tags::parse_tags(&tags),
                    rating,
                };
                let Some(app) = weak.upgrade() else { return };
                match crate::tags::set_many(&paths, &meta) {
                    Ok(()) => {
                        app.toast(i18n::tr("tags_saved"));
                        browser.reload_columns();
                    }
                    Err(e) => app.toast(&format!("{}: {e}", i18n::tr("error"))),
                }
            },
        );
    }

    fn checksum_dialog(self: &Rc<Self>) {
        let Some(b) = self.controlled_browser() else { return };
        let files: Vec<FileDataLite> = b
            .selected()
            .into_iter()
            .filter(|d| !d.is_dir)
            .map(|d| FileDataLite { name: d.name, path: d.path })
            .collect();
        if files.is_empty() {
            self.toast(i18n::tr("select_file_first"));
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut out = String::new();
            for f in files {
                match crate::details::sha256_of(&f.path) {
                    Ok(sum) => out.push_str(&format!("{}  {}\n", sum, f.name)),
                    Err(e) => out.push_str(&format!("{e}  {}\n", f.name)),
                }
            }
            let _ = tx.send(out);
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(50), move || match rx.try_recv() {
            Ok(text) => {
                if let Some(app) = weak.upgrade() {
                    dialogs::show_text(&app.window, i18n::tr("checksum"), text.trim_end());
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        });
    }

    fn create_links(self: &Rc<Self>) {
        let Some(b) = self.controlled_browser() else { return };
        let Some(dir) = b.current_dir() else { return };
        if b.is_trash() {
            return;
        }
        let targets: Vec<PathBuf> = b.selected().into_iter().map(|d| d.path).collect();
        if targets.is_empty() {
            return;
        }
        match crate::details::create_links(&dir, &targets, i18n::tr("link_suffix")) {
            Ok(made) => {
                if !made.is_empty() {
                    self.record_undo(crate::undo::UndoEntry::Created { paths: made.clone() });
                }
                b.refresh_with_selection(made.first().cloned());
                self.toast(i18n::tr("link_created"));
            }
            Err(e) => self.toast(&format!("{}: {e}", i18n::tr("error"))),
        }
    }

    fn copy_names(self: &Rc<Self>) {
        let Some(b) = self.controlled_browser() else { return };
        let names: Vec<String> = b.selected().into_iter().map(|d| d.name).collect();
        if names.is_empty() {
            return;
        }
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(&names.join("\n"));
            self.toast(i18n::tr("names_copied"));
        }
    }

    fn open_search_hit(self: &Rc<Self>, path: &Path) {
        let Some(b) = self.controlled_browser() else { return };
        if path.is_dir() {
            b.navigate(Location::Local(path.to_path_buf()), true);
        } else if let Some(parent) = path.parent() {
            b.navigate(Location::Local(parent.to_path_buf()), true);
            b.refresh_with_selection(Some(path.to_path_buf()));
        }
        self.window.present();
    }

    fn indexed_search_dialog(self: &Rc<Self>) {
        crate::indexsearch::ensure_index(std::time::Duration::from_secs(600));
        let weak = Rc::downgrade(self);
        dialogs::search_window(
            &self.window,
            i18n::tr("indexed_search"),
            i18n::tr("indexed_search_hint"),
            |query| {
                crate::indexsearch::search(query, 300)
                    .into_iter()
                    .map(|e| (e.path, String::new()))
                    .collect()
            },
            || {
                let (n, building) = crate::indexsearch::status();
                if building {
                    format!("{} ({n})", i18n::tr("indexing"))
                } else {
                    i18n::indexed_count(n)
                }
            },
            move |path| {
                if let Some(app) = weak.upgrade() {
                    app.open_search_hit(&path);
                }
            },
        );
    }

    fn tagged_files_dialog(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let tags = crate::tags::all_tags();
        let hint = if tags.is_empty() {
            i18n::tr("no_tags_yet").to_string()
        } else {
            format!("{}: {}", i18n::tr("tags"), tags.join("، "))
        };
        dialogs::search_window(
            &self.window,
            i18n::tr("tagged_files"),
            &hint,
            |query| {
                let q = query.trim();
                let (tag, min) = if let Some(rest) = q.strip_prefix("★") {
                    ("", rest.chars().count().max(1) as u8)
                } else if q.chars().all(|c| c == '★') && !q.is_empty() {
                    ("", q.chars().count() as u8)
                } else {
                    (q, 0)
                };
                let mut rows: Vec<(PathBuf, String)> = crate::tags::paths_with_tag(tag, min)
                    .into_iter()
                    .filter(|(p, _)| p.exists())
                    .map(|(p, m)| (p, m.badge()))
                    .collect();
                if q.is_empty() {
                    rows = crate::tags::paths_with_tag("", 0)
                        .into_iter()
                        .filter(|(p, _)| p.exists())
                        .map(|(p, m)| (p, m.badge()))
                        .collect();
                }
                rows
            },
            || String::new(),
            move |path| {
                if let Some(app) = weak.upgrade() {
                    app.open_search_hit(&path);
                }
            },
        );
    }
}

struct FileDataLite {
    name: String,
    path: PathBuf,
}
/// GtkApplicationWindow exposes its own actions under the "win." prefix, so
/// actions must be registered under their bare name.
fn register_action_name(name: &'static str) -> &'static str {
    name.strip_prefix("win.").unwrap_or(name)
}

/// Find the panel (Browser) that owns `widget`, by walking up the widget tree
/// to the root tagged in `Browser::new`. Used to follow keyboard focus in
/// split view.
fn browser_under(widget: Option<&gtk::Widget>) -> Option<Rc<Browser>> {
    let mut cur = widget.cloned();
    while let Some(w) = cur {
        if let Some(ptr) = unsafe { w.data::<Weak<Browser>>("parvaz-browser") } {
            if let Some(b) = unsafe { (*ptr.as_ptr()).upgrade() } {
                return Some(b);
            }
        }
        cur = w.parent();
    }
    None
}

/// Quote a string for POSIX `sh`.
fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Parse GNOME/KDE style clipboard text (`copy`/`cut` followed by file URIs).
pub fn parse_clip_payload(text: &str) -> Option<Clip> {
    let mut lines = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty());
    let first = lines.next()?;
    let (cut, first_is_header) = if first.eq_ignore_ascii_case("cut") {
        (true, true)
    } else if first.eq_ignore_ascii_case("copy") {
        (false, true)
    } else {
        (false, false)
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut consider = |line: &str| {
        if let Some(path) = uri_to_path(line) {
            if path.exists() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    };
    if first_is_header {
        for l in lines {
            consider(l);
        }
    } else {
        consider(first);
        for l in lines {
            consider(l);
        }
    }
    if paths.is_empty() {
        None
    } else {
        Some(Clip { paths, cut })
    }
}

fn uri_to_path(line: &str) -> Option<PathBuf> {
    if line.starts_with("file://") {
        gio::File::for_uri(line).path()
    } else {
        None
    }
}

/// Helper used by main to open a path given on the command line.
#[cfg(test)]
pub fn resolve_initial_arg(arg: &str) -> PathBuf {
    let p = crate::model::expand_tilde(arg);
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&p))
            .unwrap_or(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_payload_parsing() {
        let dir = std::env::temp_dir().join(format!("parvaz-test-clip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("hello world.txt");
        let b = dir.join("سلام.txt");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let uri_a = gio::File::for_path(&a).uri();
        let uri_b = gio::File::for_path(&b).uri();

        let text = format!("copy\n{uri_a}\n{uri_b}\n");
        let clip = parse_clip_payload(&text).expect("copy payload parses");
        assert!(!clip.cut);
        assert_eq!(clip.paths, vec![a.clone(), b.clone()]);

        let text = format!("cut\n{uri_a}\n{uri_a}\nfile:///definitely/missing\n");
        let clip = parse_clip_payload(&text).expect("cut payload parses");
        assert!(clip.cut);
        assert_eq!(clip.paths, vec![a.clone()]);

        // bare URI list without a header is treated as a copy
        let clip = parse_clip_payload(&uri_a).expect("plain uri parses");
        assert!(!clip.cut);
        assert_eq!(clip.paths, vec![a.clone()]);

        assert!(parse_clip_payload("just some text").is_none());
        assert!(parse_clip_payload("").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn initial_arg_and_tilde_resolution() {
        assert_eq!(crate::model::expand_tilde("~"), glib::home_dir());
        assert_eq!(crate::model::expand_tilde("~/Documents"), glib::home_dir().join("Documents"));
        assert!(resolve_initial_arg("~/Documents").is_absolute());
        assert_eq!(resolve_initial_arg("/tmp"), PathBuf::from("/tmp"));
        let rel = resolve_initial_arg("some/relative/path");
        assert!(rel.is_absolute());
        assert!(rel.ends_with("some/relative/path"));
    }

    #[test]
    fn action_key_mapping() {
        assert_eq!(column_key(SortColumn::Name), "name");
        assert_eq!(column_key(SortColumn::Size), "size");
        assert_eq!(column_key(SortColumn::Type), "type");
        assert_eq!(column_key(SortColumn::Modified), "modified");
        assert_eq!(column_from_key("size"), SortColumn::Size);
        assert_eq!(column_from_key("bogus"), SortColumn::Name);
        assert_eq!(view_key(ViewMode::List), "list");
        assert_eq!(view_key(ViewMode::Grid), "grid");
    }
}
