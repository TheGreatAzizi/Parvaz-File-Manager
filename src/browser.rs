// SPDX-License-Identifier: GPL-3.0-or-later
//! One browser tab: location bar, search, list/grid views, preview and all
//! file operations for the current directory.

use crate::app::AppState;
use crate::columnview::ColumnView;
use crate::config::{SortColumn, ViewMode};
use crate::dialogs;
use crate::fileops::{self, Job};
use crate::i18n;
use crate::model::{self, FileData, Location, SortState};
use crate::network_page::NetworkPage;
use crate::overview::Overview;
use crate::preview::Preview;
use gtk::gdk;
use gtk::gio;
use gtk::glib::{self, BoxedAnyObject};
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering as CmpOrdering;
use std::path::{Component, Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::Duration;

const W_SIZE: i32 = 68;
const W_TYPE: i32 = 132;
const W_LOC: i32 = 132;
const W_MOD: i32 = 146;
const W_PERMS: i32 = 112;
const W_OWNER: i32 = 110;
const W_TAGS: i32 = 130;

/// Optional list columns toggled from the View menu.
pub static SHOW_PERMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static SHOW_OWNER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static SHOW_TAGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Width occupied by the preview pane (widget width request + end margin).
const PREVIEW_WIDTH: i32 = 246;
const SEARCH_LIMIT: usize = 4000;
const SEARCH_DEBOUNCE_MS: u64 = 180;

struct FilterState {
    query: RefCell<String>,
}

struct SortHeader {
    col: SortColumn,
    button: gtk::Button,
    arrow: gtk::Image,
    label: gtk::Label,
}

pub struct Browser {
    /// Widget appended to the window's tab view.
    pub root: gtk::Box,
    /// Widget installed as the window header bar's title widget while active.
    pub header: gtk::Box,
    app: Weak<AppState>,

    // Navigation state.
    location: RefCell<Location>,
    back: RefCell<Vec<Location>>,
    forward: RefCell<Vec<Location>>,
    tab_page: RefCell<Option<adw::TabPage>>,

    // Header bar controls.
    back_btn: gtk::Button,
    fwd_btn: gtk::Button,
    up_btn: gtk::Button,
    crumb_stack: gtk::Stack,
    crumbs_box: gtk::Box,
    location_entry: gtk::Entry,
    search_btn: gtk::ToggleButton,
    view_btn: gtk::Button,

    // Search bar.
    search_open: Cell<bool>,
    search_revealer: gtk::Revealer,
    search_entry: gtk::SearchEntry,
    subfolders: gtk::CheckButton,
    syncing_search: Cell<bool>,
    suppress_search_change: Cell<bool>,

    // Content area.
    content_stack: gtk::Stack,
    overview: Rc<Overview>,
    network_page: Rc<NetworkPage>,
    column_header: gtk::Box,
    list_view: gtk::ListView,
    grid_view: gtk::GridView,
    status_page: adw::StatusPage,
    grid_mode: Cell<bool>,
    /// True when the list is too narrow for all columns (e.g. sidebar +
    /// preview open in a half-screen window): only Name and Size are shown.
    compact: Cell<bool>,

    // Preview pane.
    content_row: gtk::Paned,
    preview_revealer: gtk::Revealer,
    preview: Preview,

    // Status bar.
    status_label: gtk::Label,
    space_label: gtk::Label,

    // Models.
    store: gio::ListStore,
    filter: gtk::CustomFilter,
    filter_state: Rc<FilterState>,
    sorter: gtk::CustomSorter,
    sort_cell: Rc<Cell<SortState>>,
    selection: gtk::MultiSelection,

    // Loading / monitoring.
    generation: Cell<u64>,
    loading: Cell<bool>,
    load_error: RefCell<Option<String>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    monitor_gen: Cell<u64>,
    restore_selection: RefCell<Vec<PathBuf>>,
    free_space: Cell<Option<u64>>,

    // Search state.
    search_generation: Cell<u64>,
    search_busy: Cell<bool>,
    search_truncated: Cell<bool>,
    subfolder_search_on: Cell<bool>,

    // Column header buttons and the currently open context popover.
    headers: RefCell<Vec<SortHeader>>,
    popover: RefCell<Option<gtk::PopoverMenu>>,
    row_widgets: Rc<RefCell<Vec<glib::WeakRef<gtk::Widget>>>>,

    // Drag & drop state: the paths carried by the drag that started in this
    // tab, and whether that drag was consumed by one of our own drop targets.
    drag_paths: RefCell<Vec<PathBuf>>,
    drag_landed: Cell<bool>,

    // Split view: the second panel shown beside this one (F8), and the paned
    // that holds both.
    companion: RefCell<Option<Rc<Browser>>>,
    split_on: Cell<bool>,
    split_row: gtk::Paned,

    // Column view (third view mode): the linked-columns widget, whether it
    // is the active mode, and a flag marking location changes that come
    // from inside the column view itself (those must not reset it).
    column_view: Rc<ColumnView>,
    column_mode: Cell<bool>,
    column_nav: Cell<bool>,
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

fn filter_matches(obj: &glib::Object, state: &FilterState) -> bool {
    let Some(d) = model::unpack(obj) else {
        return false;
    };
    let q = state.query.borrow();
    if q.is_empty() {
        return true;
    }
    if d.name_norm.contains(q.as_str()) {
        return true;
    }
    !d.loc_norm.is_empty() && d.loc_norm.contains(q.as_str())
}

pub(crate) fn sort_compare(a: &glib::Object, b: &glib::Object, state: SortState) -> gtk::Ordering {
    let (Some(da), Some(db)) = (model::unpack(a), model::unpack(b)) else {
        return gtk::Ordering::Equal;
    };
    match model::compare_data(&da, &db, state) {
        CmpOrdering::Less => gtk::Ordering::Smaller,
        CmpOrdering::Equal => gtk::Ordering::Equal,
        CmpOrdering::Greater => gtk::Ordering::Larger,
    }
}

/// A label forced to an exact pixel width. Long text is ellipsized at the end
/// instead of widening the column.
fn fixed_label(text: &str, width: i32, xalign: f32) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(xalign);
    label.set_width_request(width);
    label.set_max_width_chars(1);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_halign(gtk::Align::Fill);
    label.set_hexpand(false);
    label.set_valign(gtk::Align::Center);
    label
}

fn split_ext(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// Pick a name like "Report (copy).pdf" that collides neither with disk nor
/// with `reserved` destinations.
fn unique_target_name(parent: &Path, name: &str, is_dir: bool, reserved: &[PathBuf]) -> String {
    let (stem, ext) = split_ext(name, is_dir);
    for i in 1..10_000u32 {
        let candidate = if i == 1 {
            format!("{stem} (copy){ext}")
        } else {
            format!("{stem} (copy {i}){ext}")
        };
        let path = parent.join(&candidate);
        if std::fs::symlink_metadata(&path).is_err() && !reserved.contains(&path) {
            return candidate;
        }
    }
    format!("{stem} (copy){ext}")
}

/// Default names for New Folder / New File that do not collide with existing
/// items: "New Folder", "New Folder 2", ... / "Untitled.txt", "Untitled 2.txt".
fn unique_new_name(parent: &Path, base: &str, is_dir: bool) -> String {
    if std::fs::symlink_metadata(parent.join(base)).is_err() {
        return base.to_string();
    }
    let (stem, ext) = split_ext(base, is_dir);
    for i in 2..10_000u32 {
        let candidate = format!("{stem} {i}{ext}");
        if std::fs::symlink_metadata(parent.join(&candidate)).is_err() {
            return candidate;
        }
    }
    format!("{stem} 2{ext}")
}

/// Serialize `paths` as a `text/uri-list` payload (CRLF-separated `file://`
/// URIs) for the drag content provider.
fn format_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        if let Ok(uri) = glib::filename_to_uri(path, None::<&str>) {
            out.push_str(&uri);
            out.push_str("\r\n");
        }
    }
    out
}

/// The drag content provider for `paths`: a `gdk::FileList` (the native GTK
/// file format, understood by every GTK application) unioned with an explicit
/// `text/uri-list` payload that browsers, terminals and non-GTK apps read.
fn provider_for_paths(paths: &[PathBuf]) -> gdk::ContentProvider {
    let files: Vec<gio::File> = paths.iter().map(gio::File::for_path).collect();
    let list = gdk::FileList::from_array(&files);
    let native = gdk::ContentProvider::for_value(&list.to_value());
    let bytes = glib::Bytes::from(format_uri_list(paths).as_bytes());
    let text = gdk::ContentProvider::for_bytes("text/uri-list", &bytes);
    gdk::ContentProvider::new_union(&[native, text])
}

/// Attach a drag source to a row: dragging starts a file drag carrying the
/// whole selection when the row is part of it, otherwise just the row itself.
fn attach_row_drag(row: &gtk::Box, weak: &Weak<Browser>) {
    let drag = gtk::DragSource::new();
    drag.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);
    let row_weak = row.downgrade();
    {
        let weak = weak.clone();
        drag.connect_prepare(move |_, _x, _y| {
            let Some(widget) = row_weak.upgrade() else {
                return None;
            };
            let Some(browser) = weak.upgrade() else {
                return None;
            };
            let pos = read_row_position(&widget);
            if pos == u32::MAX {
                return None;
            }
            let Some(d) = browser.data_at(pos) else {
                return None;
            };
            if d.is_trash {
                return None;
            }
            // Drag the whole selection when the row belongs to it.
            let selected = browser.selected();
            let paths: Vec<PathBuf> = if selected.len() > 1
                && selected.iter().any(|s| s.path == d.path)
            {
                selected.iter().map(|s| s.path.clone()).collect()
            } else {
                vec![d.path.clone()]
            };
            *browser.drag_paths.borrow_mut() = paths.clone();
            browser.drag_landed.set(false);
            Some(provider_for_paths(&paths))
        });
    }
    {
        // A drag that leaves the application as a MOVE: the receiving side
        // took the data, so the sources go to the Trash (recoverable).
        let weak = weak.clone();
        drag.connect_drag_end(move |_, _, delete_data| {
            let Some(browser) = weak.upgrade() else {
                return;
            };
            if !delete_data || browser.drag_landed.get() {
                return;
            }
            let paths = browser.drag_paths.borrow().clone();
            if paths.is_empty() {
                return;
            }
            if let Some(app) = browser.app.upgrade() {
                let plan = crate::undo::Plan::Trash(paths.clone());
                run_app_job_tracked(
                    &app,
                    bare_label(i18n::tr("move_to_trash")),
                    Job::Trash { paths },
                    None,
                    Some(plan),
                    |_| {},
                );
            }
        });
    }
    row.add_controller(drag);
}

/// Attach a drop target to a row: folders accept the drop into themselves,
/// everything else forwards to the folder currently being browsed.
fn attach_row_drop(row: &gtk::Box, weak: &Weak<Browser>) {
    let drop = gtk::DropTarget::new(
        gdk::FileList::static_type(),
        gdk::DragAction::COPY | gdk::DragAction::MOVE,
    );
    let row_weak = row.downgrade();
    {
        // Only folder rows light up while a drag passes over them: dropping
        // on anything else simply lands in the current folder.
        let weak = weak.clone();
        let row_weak = row_weak.clone();
        drop.connect_enter(move |_, _x, _y| {
            if let (Some(widget), Some(browser)) = (row_weak.upgrade(), weak.upgrade()) {
                let pos = read_row_position(&widget);
                let is_folder = pos != u32::MAX
                    && browser
                        .data_at(pos)
                        .map(|d| d.is_dir && !d.is_trash)
                        .unwrap_or(false);
                if is_folder {
                    widget.add_css_class("parvaz-drop-hover");
                }
            }
            gdk::DragAction::COPY | gdk::DragAction::MOVE
        });
    }
    {
        let row_weak = row_weak.clone();
        drop.connect_leave(move |_| {
            if let Some(widget) = row_weak.upgrade() {
                widget.remove_css_class("parvaz-drop-hover");
            }
        });
    }
    {
        let weak = weak.clone();
        drop.connect_drop(move |target, value, _x, _y| {
            let Some(widget) = row_weak.upgrade() else {
                return false;
            };
            widget.remove_css_class("parvaz-drop-hover");
            let Ok(list) = value.get::<gdk::FileList>() else {
                return false;
            };
            let mut sources: Vec<PathBuf> = list.files().iter().filter_map(gio::File::path).collect();
            if sources.is_empty() {
                return false;
            }
            let copy = target
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK);
            let Some(browser) = weak.upgrade() else {
                return false;
            };
            let pos = read_row_position(&widget);
            if pos == u32::MAX {
                return false;
            }
            let Some(d) = browser.data_at(pos) else {
                return false;
            };
            // Folders take the drop into themselves; anything else (and the
            // Trash) resolves to the folder currently being browsed.
            let dest = if d.is_dir && !d.is_trash {
                d.path.clone()
            } else {
                match browser.current_dir() {
                    Some(p) => p,
                    None => return false,
                }
            };
            // Dropping items that already live in the destination is a no-op.
            sources.retain(|s| *s != dest && s.parent() != Some(dest.as_path()));
            if sources.is_empty() {
                return false;
            }
            browser.drag_landed.set(true);
            browser.launch_copy_or_move(sources, dest, !copy);
            true
        });
    }
    row.add_controller(drop);
}

/// A drop target for a whole view: drops on empty space land in the folder
/// currently being browsed.
fn build_view_drop(weak: &Weak<Browser>) -> gtk::DropTarget {
    let drop = gtk::DropTarget::new(
        gdk::FileList::static_type(),
        gdk::DragAction::COPY | gdk::DragAction::MOVE,
    );
    let weak = weak.clone();
    drop.connect_drop(move |target, value, _x, _y| {
        let Ok(list) = value.get::<gdk::FileList>() else {
            return false;
        };
        let mut sources: Vec<PathBuf> =
            list.files().iter().filter_map(gio::File::path).collect();
        if sources.is_empty() {
            return false;
        }
        let copy = target
            .current_event_state()
            .contains(gdk::ModifierType::CONTROL_MASK);
        let Some(browser) = weak.upgrade() else {
            return false;
        };
        let Some(dest) = browser.current_dir() else {
            return false;
        };
        sources.retain(|s| *s != dest && s.parent() != Some(dest.as_path()));
        if sources.is_empty() {
            return false;
        }
        browser.drag_landed.set(true);
        browser.launch_copy_or_move(sources, dest, !copy);
        true
    });
    drop
}

/// Attach a right-click gesture to a row widget. The row's model position is
/// kept in object qdata and refreshed on every bind.
fn attach_row_gesture(row: &gtk::Box, weak: &Weak<Browser>) {
    let pos_cell = Rc::new(Cell::new(0u32));
    let pos_for_cb = pos_cell.clone();
    let weak = weak.clone();
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gdk::BUTTON_SECONDARY);
    gesture.connect_pressed(move |gesture, _n, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        let Some(browser) = weak.upgrade() else {
            return;
        };
        browser.show_row_menu(pos_for_cb.get(), &widget, x, y);
    });
    row.add_controller(gesture);
    unsafe {
        row.set_data("parvaz-row-pos", pos_cell);
    }
}

pub(crate) fn set_row_position(row: &gtk::Box, pos: u32) {
    unsafe {
        if let Some(cell) = row.data::<Rc<Cell<u32>>>("parvaz-row-pos") {
            (*cell.as_ptr()).set(pos);
        }
    }
}

/// Show or hide the lower-priority columns (middle and modified) of a list row.
/// Child order in a row: [name box, size, middle, modified].
fn set_row_compact(row: &gtk::Box, compact: bool) {
    let mut idx = 0;
    let mut child = row.first_child();
    while let Some(c) = child {
        if idx >= 2 {
            c.set_visible(!compact);
        }
        child = c.next_sibling();
        idx += 1;
    }
}

pub(crate) fn fill_list_row(row: &gtk::Box, d: &FileData, trash: bool, cut: bool, compact: bool) {
    while let Some(child) = row.first_child() {
        row.remove(&child);
    }
    if cut {
        row.add_css_class("parvaz-cut");
    } else {
        row.remove_css_class("parvaz-cut");
    }

    // Name column: icon + name (expands).
    let name_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    name_box.set_hexpand(true);
    name_box.set_valign(gtk::Align::Center);
    let icon = gtk::Image::from_icon_name(&d.icon_name);
    icon.set_pixel_size(18);
    icon.set_valign(gtk::Align::Center);
    let name = gtk::Label::new(Some(&d.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_halign(gtk::Align::Fill);
    name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name.set_max_width_chars(1);
    name.add_css_class("parvaz-row-name");
    name_box.append(&icon);
    name_box.append(&name);
    row.append(&name_box);

    // Size column.
    let size = fixed_label(&d.size_text(), W_SIZE, 1.0);
    size.add_css_class("parvaz-row-meta");
    row.append(&size);

    // Middle column: original location in Trash, relative folder in search
    // results, otherwise the file type description.
    let middle_width = if trash { W_LOC } else { W_TYPE };
    let middle = fixed_label(d.display_type(), middle_width, 0.0);
    middle.add_css_class("parvaz-row-meta");
    row.append(&middle);

    // Modified column.
    let modified = fixed_label(&d.mtime_text(), W_MOD, 0.0);
    modified.add_css_class("parvaz-row-meta");
    row.append(&modified);

    // Optional details columns (list view only; hidden in column view).
    if SHOW_PERMS.load(std::sync::atomic::Ordering::Relaxed) {
        let perms = fixed_label(&crate::details::permissions_short(&d.path), W_PERMS, 0.0);
        perms.add_css_class("parvaz-row-meta");
        perms.add_css_class("parvaz-row-perms");
        row.append(&perms);
    }
    if SHOW_OWNER.load(std::sync::atomic::Ordering::Relaxed) {
        let owner = fixed_label(&crate::details::owner_of(&d.path), W_OWNER, 0.0);
        owner.add_css_class("parvaz-row-meta");
        owner.add_css_class("parvaz-row-owner");
        row.append(&owner);
    }
    if SHOW_TAGS.load(std::sync::atomic::Ordering::Relaxed) {
        let badge = crate::tags::get(&d.path).badge();
        let tag = fixed_label(&badge, W_TAGS, 0.0);
        tag.add_css_class("parvaz-row-meta");
        tag.add_css_class("parvaz-row-tags");
        row.append(&tag);
    }

    let tooltip = if d.is_trash {
        d.location.clone()
    } else {
        d.path.to_string_lossy().to_string()
    };
    row.set_tooltip_text(Some(&tooltip));
    set_row_compact(row, compact);
}

fn fill_grid_cell(cell: &gtk::Box, d: &FileData, cut: bool, icon_size: i32) {
    while let Some(child) = cell.first_child() {
        cell.remove(&child);
    }
    if cut {
        cell.add_css_class("parvaz-cut");
    } else {
        cell.remove_css_class("parvaz-cut");
    }
    let icon_size = icon_size.clamp(32, 96);
    let icon = gtk::Image::from_icon_name(&d.icon_name);
    icon.set_pixel_size(icon_size);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    icon.set_margin_top(6);
    let name = gtk::Label::new(Some(&d.name));
    name.set_wrap(true);
    name.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    name.set_justify(gtk::Justification::Center);
    name.set_lines(2);
    name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name.set_max_width_chars(13);
    name.set_halign(gtk::Align::Center);
    name.add_css_class("parvaz-grid-label");
    cell.append(&icon);
    cell.append(&name);
    cell.set_width_request((icon_size + 52).max(100));
    cell.set_tooltip_text(Some(&d.name));
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

impl Browser {
    pub fn new(app: &Rc<AppState>, loc: Location) -> Rc<Self> {
        let init_sort = app.sort_state.get();
        let init_grid = app.view_mode.get() == ViewMode::Grid;
        let init_single_click = app.single_click.get();
        let init_search_subfolders = app.search_subfolders.get();
        let weak_app = Rc::downgrade(app);

        let browser = Rc::new_cyclic(|weak: &Weak<Browser>| {
            let weak = weak.clone();

            // ----- Models --------------------------------------------------
            let store = gio::ListStore::new::<BoxedAnyObject>();
            let filter_state = Rc::new(FilterState {
                query: RefCell::new(String::new()),
            });
            let fs = filter_state.clone();
            let custom_filter = gtk::CustomFilter::new(move |obj| filter_matches(obj, &fs));
            let filter_model =
                gtk::FilterListModel::new(Some(store.clone()), Some(custom_filter.clone()));
            filter_model.set_incremental(false);
            let sort_cell = Rc::new(Cell::new(init_sort));
            let sc = sort_cell.clone();
            let custom_sorter =
                gtk::CustomSorter::new(move |a, b| sort_compare(a, b, sc.get()));
            let sorted = gtk::SortListModel::new(Some(filter_model.clone()), Some(custom_sorter.clone()));
            sorted.set_incremental(false);
            let selection = gtk::MultiSelection::new(Some(sorted.clone()));
            let row_registry: Rc<RefCell<Vec<glib::WeakRef<gtk::Widget>>>> =
                Rc::new(RefCell::new(Vec::new()));

            // ----- Column view (third view mode) ---------------------------
            let column_view = ColumnView::new(&weak, app.show_hidden.get(), init_sort);

            // ----- Header bar title widget --------------------------------
            let header = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            header.add_css_class("parvaz-header");
            header.set_hexpand(true);
            header.set_valign(gtk::Align::Center);

            let back_btn = gtk::Button::from_icon_name("go-previous-symbolic");
            back_btn.set_tooltip_text(Some(&format!("{} (Alt+Left)", i18n::tr("back"))));
            back_btn.add_css_class("flat");
            back_btn.add_css_class("parvaz-header-btn");
            back_btn.set_sensitive(false);

            let fwd_btn = gtk::Button::from_icon_name("go-next-symbolic");
            fwd_btn.set_tooltip_text(Some(&format!("{} (Alt+Right)", i18n::tr("forward"))));
            fwd_btn.add_css_class("flat");
            fwd_btn.add_css_class("parvaz-header-btn");
            fwd_btn.set_sensitive(false);

            let up_btn = gtk::Button::from_icon_name("go-up-symbolic");
            up_btn.set_tooltip_text(Some(&format!("{} (Alt+Up)", i18n::tr("up"))));
            up_btn.add_css_class("flat");
            up_btn.add_css_class("parvaz-header-btn");
            up_btn.set_sensitive(false);

            let crumbs_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
            crumbs_box.add_css_class("parvaz-crumbs");
            crumbs_box.set_valign(gtk::Align::Center);
            let crumbs_scroll = gtk::ScrolledWindow::new();
            crumbs_scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
            crumbs_scroll.set_propagate_natural_height(true);
            crumbs_scroll.set_child(Some(&crumbs_box));
            crumbs_scroll.set_hexpand(true);
            crumbs_scroll.set_valign(gtk::Align::Center);
            crumbs_scroll.add_css_class("parvaz-crumbs-scroll");

            let location_entry = gtk::Entry::new();
            location_entry.set_placeholder_text(Some(i18n::tr("location_placeholder")));
            location_entry.set_hexpand(true);
            location_entry.add_css_class("parvaz-location-entry");

            let crumb_stack = gtk::Stack::new();
            crumb_stack.set_hexpand(true);
            crumb_stack.set_vhomogeneous(false);
            crumb_stack.set_hhomogeneous(false);
            crumb_stack.add_named(&crumbs_scroll, Some("crumbs"));
            crumb_stack.add_named(&location_entry, Some("location"));
            crumb_stack.set_visible_child_name("crumbs");

            let search_btn = gtk::ToggleButton::new();
            search_btn.set_child(Some(&gtk::Image::from_icon_name("system-search-symbolic")));
            search_btn.set_tooltip_text(Some(&format!("{} (Ctrl+F)", i18n::tr("search"))));
            search_btn.add_css_class("flat");
            search_btn.add_css_class("parvaz-header-btn");

            let view_btn = gtk::Button::from_icon_name(if init_grid {
                "view-list-symbolic"
            } else {
                "view-grid-symbolic"
            });
            view_btn.set_tooltip_text(Some(&format!(
                "{} (Ctrl+{})",
                if init_grid {
                    i18n::tr("view_switch_to_list")
                } else {
                    i18n::tr("view_switch_to_grid")
                },
                if init_grid { 1 } else { 2 }
            )));
            view_btn.add_css_class("flat");
            view_btn.add_css_class("parvaz-header-btn");

            header.append(&back_btn);
            header.append(&fwd_btn);
            header.append(&up_btn);
            header.append(&crumb_stack);
            header.append(&search_btn);
            header.append(&view_btn);

            // ----- Search bar ---------------------------------------------
            let search_entry = gtk::SearchEntry::new();
            search_entry.set_hexpand(true);
            search_entry.set_placeholder_text(Some(i18n::tr("search_placeholder")));
            search_entry.add_css_class("parvaz-search-entry");

            let subfolders = gtk::CheckButton::with_label(i18n::tr("subfolders"));
            subfolders.set_tooltip_text(Some(i18n::tr("subfolders_tooltip")));
            subfolders.set_valign(gtk::Align::Center);
            subfolders.set_active(init_search_subfolders);

            let clear_search_btn = gtk::Button::from_icon_name("edit-clear-symbolic");
            clear_search_btn.set_tooltip_text(Some(i18n::tr("clear_search")));
            clear_search_btn.add_css_class("flat");
            clear_search_btn.add_css_class("parvaz-search-close");
            clear_search_btn.set_valign(gtk::Align::Center);

            let search_inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            search_inner.add_css_class("parvaz-searchbar");
            search_inner.append(&search_entry);
            search_inner.append(&subfolders);
            search_inner.append(&clear_search_btn);

            let search_revealer = gtk::Revealer::new();
            search_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
            search_revealer.set_transition_duration(160);
            search_revealer.set_child(Some(&search_inner));
            search_revealer.set_reveal_child(false);

            // ----- List view ----------------------------------------------
            let list_factory = gtk::SignalListItemFactory::new();
            {
                let weak = weak.clone();
                let reg = row_registry.clone();
                list_factory.connect_setup(move |_, item| {
                    let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
                        return;
                    };
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    row.add_css_class("parvaz-row");
                    row.set_hexpand(true);
                    attach_row_gesture(&row, &weak);
                    attach_row_drag(&row, &weak);
                    attach_row_drop(&row, &weak);
                    let w: gtk::Widget = row.clone().upcast();
                    reg.borrow_mut().push(w.downgrade());
                    list_item.set_child(Some(&row));
                });
            }
            {
                let weak = weak.clone();
                list_factory.connect_bind(move |_, item| {
                    let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
                        return;
                    };
                    let Some(obj) = list_item.item() else { return };
                    let Some(d) = model::unpack(&obj) else { return };
                    let Some(row) = list_item.child().and_then(|c| c.downcast::<gtk::Box>().ok())
                    else {
                        return;
                    };
                    set_row_position(&row, list_item.position());
                    let browser = weak.upgrade();
                    let trash = browser.as_ref().map(|b| b.is_trash()).unwrap_or(false);
                    let compact = browser.as_ref().map(|b| b.compact.get()).unwrap_or(false);
                    let cut = browser
                        .as_ref()
                        .and_then(|b| b.app.upgrade())
                        .and_then(|a| a.clip())
                        .map(|c| c.cut && c.paths.contains(&d.path))
                        .unwrap_or(false);
                    fill_list_row(&row, &d, trash, cut, compact);
                });
            }

            let list_view = gtk::ListView::new(Some(selection.clone()), Some(list_factory));
            list_view.set_show_separators(false);
            list_view.set_enable_rubberband(true);
            list_view.set_single_click_activate(init_single_click);
            list_view.add_css_class("parvaz-list");
            list_view.set_hexpand(true);
            list_view.set_vexpand(true);

            let column_header = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            column_header.add_css_class("parvaz-column-header");
            column_header.set_visible(false);

            let list_scroll = gtk::ScrolledWindow::new();
            list_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
            list_scroll.set_child(Some(&list_view));
            list_scroll.set_hexpand(true);
            list_scroll.set_vexpand(true);
            list_scroll.add_css_class("parvaz-list-scroll");

            let list_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
            list_page.set_hexpand(true);
            list_page.set_vexpand(true);
            list_page.append(&column_header);
            list_page.append(&list_scroll);

            // ----- Grid view ----------------------------------------------
            let grid_factory = gtk::SignalListItemFactory::new();
            {
                let weak = weak.clone();
                let reg = row_registry.clone();
                grid_factory.connect_setup(move |_, item| {
                    let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
                        return;
                    };
                    let cell = gtk::Box::new(gtk::Orientation::Vertical, 4);
                    cell.add_css_class("parvaz-grid-cell");
                    cell.set_halign(gtk::Align::Fill);
                    cell.set_hexpand(true);
                    cell.set_valign(gtk::Align::Start);
                    cell.set_width_request(100);
                    attach_row_gesture(&cell, &weak);
                    attach_row_drag(&cell, &weak);
                    attach_row_drop(&cell, &weak);
                    let w: gtk::Widget = cell.clone().upcast();
                    reg.borrow_mut().push(w.downgrade());
                    list_item.set_child(Some(&cell));
                });
            }
            {
                let weak = weak.clone();
                grid_factory.connect_bind(move |_, item| {
                    let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
                        return;
                    };
                    let Some(obj) = list_item.item() else { return };
                    let Some(d) = model::unpack(&obj) else { return };
                    let Some(cell) = list_item.child().and_then(|c| c.downcast::<gtk::Box>().ok())
                    else {
                        return;
                    };
                    set_row_position(&cell, list_item.position());
                    let browser = weak.upgrade();
                    let app = browser.as_ref().and_then(|b| b.app.upgrade());
                    let cut = app
                        .as_ref()
                        .and_then(|a| a.clip())
                        .map(|c| c.cut && c.paths.contains(&d.path))
                        .unwrap_or(false);
                    let icon_size = app.as_ref().map(|a| a.grid_icon_size.get()).unwrap_or(48);
                    fill_grid_cell(&cell, &d, cut, icon_size);
                    // Kick off an async thumbnail for images. The cell is
                    // tagged with the path it shows so a recycled cell
                    // ignores stale results (see thumbs.rs).
                    if d.thumb_ok {
                        unsafe {
                            cell.set_data("parvaz-thumb-path", d.path.clone());
                        }
                        crate::thumbs::load_for_cell(&d.path, icon_size, &cell);
                    } else {
                        unsafe {
                            cell.set_data("parvaz-thumb-path", PathBuf::new());
                        }
                    }
                });
            }

            let grid_view = gtk::GridView::new(Some(selection.clone()), Some(grid_factory));
            grid_view.set_min_columns(2);
            grid_view.set_max_columns(16);
            grid_view.set_single_click_activate(init_single_click);
            grid_view.add_css_class("parvaz-grid");
            grid_view.set_hexpand(true);
            grid_view.set_vexpand(true);

            let grid_scroll = gtk::ScrolledWindow::new();
            grid_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
            grid_scroll.set_child(Some(&grid_view));
            grid_scroll.set_hexpand(true);
            grid_scroll.set_vexpand(true);
            grid_scroll.add_css_class("parvaz-grid-scroll");

            // ----- Drag & drop: empty space --------------------------------
            // Drops that miss every row (empty area inside either view) land
            // in the folder currently being browsed.
            {
                let weak_list = weak.clone();
                let drop_list = build_view_drop(&weak_list);
                list_view.add_controller(drop_list);
            }
            {
                let weak_grid = weak.clone();
                let drop_grid = build_view_drop(&weak_grid);
                grid_view.add_controller(drop_grid);
            }

            // ----- Status / loading pages ---------------------------------
            let status_page = adw::StatusPage::new();
            status_page.set_hexpand(true);
            status_page.set_vexpand(true);

            let loading_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
            loading_box.set_halign(gtk::Align::Center);
            loading_box.set_valign(gtk::Align::Center);
            loading_box.set_hexpand(true);
            loading_box.set_vexpand(true);
            let spinner = gtk::Spinner::new();
            spinner.set_size_request(32, 32);
            spinner.start();
            let loading_label = gtk::Label::new(Some(&format!("{}…", i18n::loading_folder_name())));
            loading_label.add_css_class("dim-label");
            loading_box.append(&spinner);
            loading_box.append(&loading_label);

            let overview = Overview::new(weak_app.clone());
            let network_page = NetworkPage::new(weak_app.clone());

            let content_stack = gtk::Stack::new();
            content_stack.set_hexpand(true);
            content_stack.set_vexpand(true);
            content_stack.set_vhomogeneous(false);
            content_stack.set_hhomogeneous(false);
            content_stack.add_named(&list_page, Some("list"));
            content_stack.add_named(&grid_scroll, Some("grid"));
            content_stack.add_named(&column_view.widget, Some("columns"));
            content_stack.add_named(&overview.widget, Some("overview"));
            content_stack.add_named(&network_page.widget, Some("network"));
            content_stack.add_named(&status_page, Some("status"));
            content_stack.add_named(&loading_box, Some("loading"));
            content_stack.set_visible_child_name("loading");

            // Primary click on empty space inside the views clears selection
            // (clicks on rows are left to the view itself).
            {
                let weak = weak.clone();
                let list_w = list_view.clone();
                let grid_w = grid_view.clone();
                let gesture = gtk::GestureClick::new();
                gesture.set_button(gdk::BUTTON_PRIMARY);
                gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
                gesture.connect_pressed(move |gesture, _n, x, y| {
                    let Some(widget) = gesture.widget() else {
                        return;
                    };
                    let list_ptr = list_w.as_ptr() as usize;
                    let grid_ptr = grid_w.as_ptr() as usize;
                    let mut cur = widget.pick(x, y, gtk::PickFlags::DEFAULT);
                    while let Some(w) = cur {
                        if w.has_css_class("parvaz-row") || w.has_css_class("parvaz-grid-cell") {
                            return;
                        }
                        let ptr = w.as_ptr() as usize;
                        if ptr == list_ptr || ptr == grid_ptr {
                            if let Some(b) = weak.upgrade() {
                                if b.selection.n_items() > 0 {
                                    let _ = b.selection.unselect_all();
                                }
                            }
                            return;
                        }
                        cur = w.parent();
                    }
                });
                content_stack.add_controller(gesture);
            }

            // Right click on empty space (or on the empty/error status page).
            {
                let weak = weak.clone();
                let gesture = gtk::GestureClick::new();
                gesture.set_button(gdk::BUTTON_SECONDARY);
                gesture.connect_pressed(move |gesture, _n, x, y| {
                    let Some(widget) = gesture.widget() else {
                        return;
                    };
                    // Clicks on a row are handled by that row's own gesture.
                    if let Some(mut w) = widget.pick(x, y, gtk::PickFlags::DEFAULT) {
                        loop {
                            if w.has_css_class("parvaz-row") || w.has_css_class("parvaz-grid-cell") {
                                return;
                            }
                            match w.parent() {
                                Some(p) => w = p,
                                None => break,
                            }
                        }
                    }
                    if let Some(b) = weak.upgrade() {
                        b.show_empty_menu(&widget, x, y);
                    }
                });
                content_stack.add_controller(gesture);
            }

            // ----- Preview pane -------------------------------------------
            let preview = Preview::new();
            let preview_revealer = gtk::Revealer::new();
            preview_revealer.set_transition_type(if i18n::is_rtl() {
                gtk::RevealerTransitionType::SlideRight
            } else {
                gtk::RevealerTransitionType::SlideLeft
            });
            preview_revealer.set_transition_duration(180);
            preview_revealer.set_reveal_child(false);
            preview_revealer.set_child(Some(&preview.widget));
            preview_revealer.set_valign(gtk::Align::Fill);
            preview_revealer.set_hexpand(false);

            // A GtkPaned gives the preview a deterministic width. A plain
            // horizontal Box would first hand out extra space to every child
            // up to its natural width (GtkBoxLayout), which made the preview
            // swallow half of the file list.
            let content_row = gtk::Paned::new(gtk::Orientation::Horizontal);
            content_row.set_hexpand(true);
            content_row.set_vexpand(true);
            content_row.set_start_child(Some(&content_stack));
            content_row.set_end_child(Some(&preview_revealer));
            content_row.set_resize_start_child(true);
            content_row.set_resize_end_child(false);
            content_row.set_shrink_start_child(false);
            content_row.set_shrink_end_child(false);
            content_row.set_position(100_000);
            {
                let revealer_weak = preview_revealer.downgrade();
                content_row.connect_notify_local(Some("width"), move |paned, _| {
                    let Some(revealer) = revealer_weak.upgrade() else {
                        return;
                    };
                    let w = paned.width();
                    if w <= 0 {
                        return;
                    }
                    let target = if revealer.reveals_child() {
                        (w - PREVIEW_WIDTH).max(0)
                    } else {
                        w
                    };
                    if paned.position() != target {
                        paned.set_position(target);
                    }
                });
            }
            {
                // While the hide animation runs the paned clamps the position
                // to leave room for the still-visible revealer; once the
                // revealer has fully collapsed give the whole width back to
                // the file list.
                let weak = weak.clone();
                preview_revealer.connect_child_revealed_notify(move |rev| {
                    if rev.reveals_child() {
                        return;
                    }
                    if let Some(b) = weak.upgrade() {
                        let w = b.content_row.width();
                        if w > 0 && b.content_row.position() != w {
                            b.content_row.set_position(w);
                        }
                    }
                });
            }

            // ----- Status bar ---------------------------------------------
            let status_label = gtk::Label::new(None);
            status_label.set_xalign(0.0);
            status_label.set_hexpand(true);
            status_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            status_label.add_css_class("parvaz-status-text");
            let space_label = gtk::Label::new(None);
            space_label.set_xalign(1.0);
            space_label.add_css_class("dim-label");
            space_label.add_css_class("parvaz-status-text");
            let status_bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            status_bar.add_css_class("parvaz-statusbar");
            status_bar.set_hexpand(true);
            status_bar.append(&status_label);
            status_bar.append(&space_label);

            // ----- Assemble root ------------------------------------------
            // A horizontal Paned holds the main listing and (in split view)
            // a companion panel; with no end child the main listing takes the
            // whole width.
            let split_row = gtk::Paned::new(gtk::Orientation::Horizontal);
            split_row.set_hexpand(true);
            split_row.set_vexpand(true);
            split_row.set_start_child(Some(&content_row));
            split_row.set_resize_start_child(true);
            split_row.set_resize_end_child(true);
            split_row.set_shrink_start_child(false);
            split_row.set_shrink_end_child(true);

            let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
            root.add_css_class("parvaz-browser");
            root.set_hexpand(true);
            root.set_vexpand(true);
            root.append(&search_revealer);
            root.append(&split_row);
            root.append(&status_bar);

            // Tag the panel root so the app can follow clicks and keyboard
            // focus into the panel the user is working in (split view).
            unsafe {
                root.set_data("parvaz-browser", weak.clone());
            }
            {
                let gesture = gtk::GestureClick::new();
                gesture.set_button(0);
                gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
                let weak_app2 = weak_app.clone();
                let weak_self = weak.clone();
                gesture.connect_pressed(move |_, _, _, _| {
                    if let (Some(app), Some(b)) = (weak_app2.upgrade(), weak_self.upgrade()) {
                        app.set_control_browser(b);
                    }
                });
                root.add_controller(gesture);
            }

            // ----- Signals ------------------------------------------------
            {
                let weak = weak.clone();
                back_btn.connect_clicked(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.go_back();
                    }
                });
            }
            {
                let weak = weak.clone();
                fwd_btn.connect_clicked(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.go_forward();
                    }
                });
            }
            {
                let weak = weak.clone();
                up_btn.connect_clicked(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.go_up();
                    }
                });
            }
            {
                let weak = weak.clone();
                search_btn.connect_toggled(move |btn| {
                    let Some(b) = weak.upgrade() else { return };
                    if b.syncing_search.get() {
                        return;
                    }
                    if btn.is_active() {
                        b.open_search(None);
                    } else {
                        b.close_search(true, true);
                    }
                });
            }
            {
                let weak = weak.clone();
                view_btn.connect_clicked(move |_| {
                    if let Some(b) = weak.upgrade() {
                        if let Some(app) = b.app.upgrade() {
                            app.toggle_view_mode();
                        }
                    }
                });
            }
            {
                let weak = weak.clone();
                location_entry.connect_activate(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.commit_location();
                    }
                });
            }
            {
                // Escape inside the location entry cancels editing.
                let weak = weak.clone();
                let key = gtk::EventControllerKey::new();
                key.set_propagation_phase(gtk::PropagationPhase::Capture);
                key.connect_key_pressed(move |_, keyval, _, _| {
                    if keyval == gdk::Key::Escape {
                        if let Some(b) = weak.upgrade() {
                            b.cancel_location_edit();
                        }
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                });
                location_entry.add_controller(key);
            }
            {
                let weak = weak.clone();
                search_entry.connect_search_changed(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.on_search_text_changed();
                    }
                });
            }
            {
                let weak = weak.clone();
                search_entry.connect_activate(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.activate_search_result();
                    }
                });
            }
            {
                // Arrow-Down in the search entry jumps into the result list.
                let weak = weak.clone();
                let key = gtk::EventControllerKey::new();
                key.connect_key_pressed(move |_, keyval, _, _| {
                    if keyval == gdk::Key::Down || keyval == gdk::Key::KP_Down {
                        if let Some(b) = weak.upgrade() {
                            if b.focus_results() {
                                return glib::Propagation::Stop;
                            }
                        }
                    }
                    glib::Propagation::Proceed
                });
                search_entry.add_controller(key);
            }
            {
                let weak = weak.clone();
                search_entry.connect_stop_search(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.close_search(true, true);
                    }
                });
            }
            {
                let weak = weak.clone();
                subfolders.connect_toggled(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.on_subfolders_toggled();
                    }
                });
            }
            {
                let weak = weak.clone();
                clear_search_btn.connect_clicked(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.close_search(true, true);
                    }
                });
            }
            {
                let weak = weak.clone();
                list_view.connect_activate(move |_, pos| {
                    if let Some(b) = weak.upgrade() {
                        b.open_position(pos, false);
                    }
                });
            }
            {
                let weak = weak.clone();
                grid_view.connect_activate(move |_, pos| {
                    if let Some(b) = weak.upgrade() {
                        b.open_position(pos, false);
                    }
                });
            }
            {
                let weak = weak.clone();
                selection.connect_selection_changed(move |_, _, _| {
                    if let Some(b) = weak.upgrade() {
                        b.refresh_ui_state();
                    }
                });
            }
            {
                let weak = weak.clone();
                selection.connect_items_changed(move |_, _, _, _| {
                    if let Some(b) = weak.upgrade() {
                        b.refresh_ui_state();
                    }
                });
            }

            Self {
                root,
                header,
                app: weak_app,
                location: RefCell::new(loc),
                back: RefCell::new(Vec::new()),
                forward: RefCell::new(Vec::new()),
                tab_page: RefCell::new(None),
                back_btn,
                fwd_btn,
                up_btn,
                crumb_stack,
                crumbs_box,
                location_entry,
                search_btn,
                view_btn,
                search_open: Cell::new(false),
                search_revealer,
                search_entry,
                subfolders,
                syncing_search: Cell::new(false),
                suppress_search_change: Cell::new(false),
                content_stack,
                overview,
                network_page,
                column_header,
                list_view,
                grid_view,
                status_page,
                grid_mode: Cell::new(init_grid),
                compact: Cell::new(false),
                content_row,
                preview_revealer,
                preview,
                status_label,
                space_label,
                store,
                filter: custom_filter,
                filter_state,
                sorter: custom_sorter,
                sort_cell,
                selection,
                generation: Cell::new(0),
                loading: Cell::new(true),
                load_error: RefCell::new(None),
                monitor: RefCell::new(None),
                monitor_gen: Cell::new(0),
                restore_selection: RefCell::new(Vec::new()),
                free_space: Cell::new(None),
                search_generation: Cell::new(0),
                search_busy: Cell::new(false),
                search_truncated: Cell::new(false),
                subfolder_search_on: Cell::new(false),
                headers: RefCell::new(Vec::new()),
                popover: RefCell::new(None),
                row_widgets: row_registry,
                drag_paths: RefCell::new(Vec::new()),
                drag_landed: Cell::new(false),
                companion: RefCell::new(None),
                split_on: Cell::new(false),
                split_row,
                column_view,
                column_mode: Cell::new(app.view_mode.get() == ViewMode::Columns),
                column_nav: Cell::new(false),
            }
        });

        browser.finish_init();
        browser
    }

    fn finish_init(self: &Rc<Self>) {
        self.rebuild_crumbs();
        self.update_columns();
        self.update_sort_header();
        self.update_nav_buttons();
        self.update_search_for_location();
        self.update_view_page();
        self.update_status();
    }
}

// ---------------------------------------------------------------------------
// Basic accessors / tab metadata
// ---------------------------------------------------------------------------

impl Browser {
    pub fn attach_page(&self, page: adw::TabPage) {
        *self.tab_page.borrow_mut() = Some(page);
    }

    pub fn tab_page(&self) -> Option<adw::TabPage> {
        self.tab_page.borrow().clone()
    }

    pub fn current_location(&self) -> Location {
        self.location.borrow().clone()
    }

    pub fn current_dir(&self) -> Option<PathBuf> {
        match &*self.location.borrow() {
            Location::Local(p) => Some(p.clone()),
            Location::Trash | Location::Computer | Location::Network => None,
        }
    }

    pub fn is_trash(&self) -> bool {
        self.location.borrow().is_trash()
    }

    pub fn is_computer(&self) -> bool {
        self.location.borrow().is_computer()
    }

    pub fn is_network(&self) -> bool {
        self.location.borrow().is_network()
    }

    pub fn tab_title(&self) -> String {
        if self.subfolder_search_on.get() {
            i18n::tr("search_results_tab").to_string()
        } else {
            let loc = self.location.borrow();
            if let Location::Local(p) = &*loc {
                // GVfs mount roots are named after their internal id
                // (mtp:host=...); show the user-facing device name instead.
                if let Some((root, name)) = crate::devices::gvfs_mount_info(p) {
                    if *p == root {
                        return name;
                    }
                }
            }
            loc.tab_title()
        }
    }

    pub fn tab_tooltip(&self) -> String {
        if self.subfolder_search_on.get() {
            format!(
                "{} — {}",
                i18n::tr("search_results_tab"),
                self.location.borrow().display_path()
            )
        } else {
            self.location.borrow().display_path()
        }
    }

    pub fn tab_icon_name(&self) -> &'static str {
        if self.subfolder_search_on.get() {
            "system-search-symbolic"
        } else {
            match &*self.location.borrow() {
                Location::Trash => "user-trash-symbolic",
                Location::Computer => "computer-symbolic",
                Location::Network => "network-workgroup-symbolic",
                Location::Local(p) if *p == glib::home_dir() => "user-home-symbolic",
                Location::Local(_) => "folder-symbolic",
            }
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.borrow().is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.borrow().is_empty()
    }

    pub fn visible_count(&self) -> usize {
        if self.column_mode.get() {
            return self.column_view.visible_count();
        }
        self.selection.n_items() as usize
    }

    fn show_hidden_flag(&self) -> bool {
        self.app.upgrade().map(|a| a.show_hidden.get()).unwrap_or(false)
    }

    /// Ask the app to refresh tab title and actions after our state changed.
    fn notify_tab_changed(self: &Rc<Self>) {
        if let Some(app) = self.app.upgrade() {
            app.on_browser_location_changed(self);
        }
    }

    pub fn set_restore_selection(&self, select: Vec<PathBuf>) {
        *self.restore_selection.borrow_mut() = select;
    }
}

// ---------------------------------------------------------------------------
// Crumbs and location editing
// ---------------------------------------------------------------------------

impl Browser {
    fn rebuild_crumbs(self: &Rc<Self>) {
        while let Some(child) = self.crumbs_box.first_child() {
            self.crumbs_box.remove(&child);
        }
        let loc = self.current_location();
        match loc {
            Location::Computer => {
                self.add_crumb_button(
                    Location::Computer,
                    Some("computer-symbolic"),
                    i18n::tr("computer"),
                    i18n::tr("computer"),
                    true,
                );
            }
            Location::Network => {
                self.add_crumb_button(
                    Location::Network,
                    Some("network-workgroup-symbolic"),
                    i18n::tr("local_network"),
                    i18n::tr("local_network_subtitle"),
                    true,
                );
            }
            Location::Trash => {
                self.add_crumb_button(
                    Location::Trash,
                    Some("user-trash-symbolic"),
                    i18n::tr("trash"),
                    i18n::tr("trash"),
                    true,
                );
            }
            Location::Local(path) => {
                let home = glib::home_dir();
                let mut crumbs: Vec<(Location, Option<&'static str>, String, String)> = Vec::new();
                if let Some((root, name)) = crate::devices::gvfs_mount_info(&path) {
                    // Mounted phones / network shares: start at the device
                    // name rather than /run/user/1000/gvfs/mtp:host=...
                    crumbs.push((
                        Location::Local(root.clone()),
                        Some("folder-remote-symbolic"),
                        name,
                        root.to_string_lossy().to_string(),
                    ));
                    let mut acc = root.clone();
                    if let Ok(rel) = path.strip_prefix(&root) {
                        for comp in rel.components() {
                            if let Component::Normal(part) = comp {
                                acc.push(part);
                                crumbs.push((
                                    Location::Local(acc.clone()),
                                    None,
                                    part.to_string_lossy().to_string(),
                                    model::display_path(&acc),
                                ));
                            }
                        }
                    }
                } else if path == home {
                    crumbs.push((
                        Location::Local(home.clone()),
                        Some("user-home-symbolic"),
                        i18n::tr("home").to_string(),
                        home.to_string_lossy().to_string(),
                    ));
                } else if let Ok(rel) = path.strip_prefix(&home) {
                    crumbs.push((
                        Location::Local(home.clone()),
                        Some("user-home-symbolic"),
                        i18n::tr("home").to_string(),
                        home.to_string_lossy().to_string(),
                    ));
                    let mut acc = home.clone();
                    for comp in rel.components() {
                        if let Component::Normal(part) = comp {
                            acc.push(part);
                            crumbs.push((
                                Location::Local(acc.clone()),
                                None,
                                part.to_string_lossy().to_string(),
                                model::display_path(&acc),
                            ));
                        }
                    }
                } else {
                    crumbs.push((
                        Location::Local(PathBuf::from("/")),
                        None,
                        "/".to_string(),
                        "/".to_string(),
                    ));
                    let mut acc = PathBuf::from("/");
                    for comp in path.components() {
                        if let Component::Normal(part) = comp {
                            acc.push(part);
                            crumbs.push((
                                Location::Local(acc.clone()),
                                None,
                                part.to_string_lossy().to_string(),
                                model::display_path(&acc),
                            ));
                        }
                    }
                }
                let last = crumbs.len().saturating_sub(1);
                for (i, (target, icon, label, tip)) in crumbs.into_iter().enumerate() {
                    if i > 0 {
                        let sep = gtk::Image::from_icon_name("go-next-symbolic");
                        sep.set_pixel_size(12);
                        sep.add_css_class("dim-label");
                        sep.add_css_class("parvaz-crumb-sep");
                        sep.set_valign(gtk::Align::Center);
                        self.crumbs_box.append(&sep);
                    }
                    self.add_crumb_button(target, icon, &label, &tip, i == last);
                }
            }
        }
    }

    fn add_crumb_button(
        self: &Rc<Self>,
        target: Location,
        icon: Option<&str>,
        label: &str,
        tooltip: &str,
        current: bool,
    ) {
        let btn = gtk::Button::new();
        btn.add_css_class("flat");
        btn.add_css_class("parvaz-crumb");
        if current {
            btn.add_css_class("current");
        }
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        if let Some(icon) = icon {
            let img = gtk::Image::from_icon_name(icon);
            img.set_pixel_size(15);
            img.set_valign(gtk::Align::Center);
            content.append(&img);
        }
        let lbl = gtk::Label::new(Some(label));
        lbl.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        lbl.set_max_width_chars(24);
        lbl.set_valign(gtk::Align::Center);
        content.append(&lbl);
        btn.set_child(Some(&content));
        btn.set_tooltip_text(Some(tooltip));
        let weak = Rc::downgrade(self);
        btn.connect_clicked(move |_| {
            if let Some(b) = weak.upgrade() {
                b.navigate(target.clone(), true);
            }
        });
        self.crumbs_box.append(&btn);
    }

    fn update_nav_buttons(&self) {
        self.back_btn.set_sensitive(self.can_go_back());
        self.fwd_btn.set_sensitive(self.can_go_forward());
        let has_parent = !self.is_trash()
            && self
                .current_dir()
                .and_then(|d| d.parent().map(|_| ()))
                .is_some();
        self.up_btn.set_sensitive(has_parent);
    }

    fn update_search_for_location(&self) {
        let overview = self.location.borrow().is_overview_page();
        let trash = self.is_trash();
        self.subfolders.set_sensitive(!trash && !overview);
        self.search_btn
            .set_sensitive(!overview && !self.column_mode.get());
        let sub_on =
            self.subfolders.is_active() && !trash && !overview && self.current_dir().is_some();
        let placeholder = if sub_on {
            i18n::tr("search_results_placeholder")
        } else {
            i18n::tr("search_placeholder")
        };
        self.search_entry.set_placeholder_text(Some(placeholder));
    }

    /// Show the editable location entry (Ctrl+L, `/`, `~` or a typed char).
    pub fn start_location_edit(self: &Rc<Self>, prefill: Option<&str>) {
        let text = match prefill {
            Some(s) => s.to_string(),
            None => match &*self.location.borrow() {
                Location::Local(p) => model::display_path(p),
                Location::Trash => "trash:///".to_string(),
                Location::Computer | Location::Network => String::new(),
            },
        };
        self.crumb_stack.set_visible_child_name("location");
        self.location_entry.set_text(&text);
        self.location_entry.grab_focus();
        if prefill.is_some() {
            self.location_entry.set_position(-1);
        } else {
            let len = self.location_entry.text().chars().count() as i32;
            self.location_entry.select_region(0, len);
        }
    }

    fn hide_location_edit(&self) {
        self.crumb_stack.set_visible_child_name("crumbs");
    }

    pub fn cancel_location_edit(self: &Rc<Self>) {
        self.hide_location_edit();
        self.focus_content();
    }

    pub fn commit_location(self: &Rc<Self>) {
        let raw = self.location_entry.text().trim().to_string();
        if raw.is_empty() {
            self.cancel_location_edit();
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        if raw == "trash:///" || raw == "trash://" || raw == "trash:" {
            self.hide_location_edit();
            self.navigate(Location::Trash, true);
            return;
        }
        if let Some((scheme, _)) = raw.split_once("://") {
            if !scheme.eq_ignore_ascii_case("file")
                && (crate::network::is_supported_scheme(scheme)
                    || crate::network::is_remote_uri(&raw))
            {
                self.hide_location_edit();
                crate::network::open_uri(&app, &raw);
                return;
            }
        }
        let expanded: PathBuf = if raw.starts_with("file://") {
            match gio::File::for_uri(&raw).path() {
                Some(p) => p,
                None => {
                    app.toast(i18n::tr("file_not_found"));
                    return;
                }
            }
        } else if raw.starts_with('/') || raw == "~" || raw.starts_with("~/") {
            model::expand_tilde(&raw)
        } else {
            let base = self.current_dir().unwrap_or_else(glib::home_dir);
            base.join(model::expand_tilde(&raw))
        };
        let resolved = std::fs::canonicalize(&expanded).unwrap_or(expanded);
        if !resolved.exists() {
            app.toast(i18n::tr("file_not_found"));
            return;
        }
        self.hide_location_edit();
        if resolved.is_dir() {
            self.navigate(Location::Local(resolved), true);
        } else if let Some(parent) = resolved.parent() {
            let parent = parent.to_path_buf();
            self.navigate(Location::Local(parent), true);
            let mut restore = self.restore_selection.borrow_mut();
            restore.clear();
            restore.push(resolved);
        }
    }
}

// ---------------------------------------------------------------------------
// Navigation and loading
// ---------------------------------------------------------------------------

impl Browser {
    pub fn start(self: &Rc<Self>) {
        self.setup_monitor();
        self.rebuild_crumbs();
        self.update_columns();
        self.update_nav_buttons();
        self.update_search_for_location();
        self.load_current();
        self.notify_tab_changed();
        self.update_compact();
        if self.column_mode.get() {
            self.sync_column_root();
        }
    }

    pub fn navigate(self: &Rc<Self>, loc: Location, record: bool) {
        let current = self.current_location();
        if loc == current {
            self.column_nav.set(false);
            self.hide_location_edit();
            self.close_search(false, false);
            self.reload();
            return;
        }
        if record {
            let mut back = self.back.borrow_mut();
            back.push(current);
            if back.len() > 100 {
                back.remove(0);
            }
            drop(back);
            self.forward.borrow_mut().clear();
        }
        self.enter_location(loc);
    }

    fn enter_location(self: &Rc<Self>, loc: Location) {
        self.hide_location_edit();
        self.close_search(false, false);
        let is_network = loc.is_network();
        *self.location.borrow_mut() = loc;
        if is_network {
            if let Some(app) = self.app.upgrade() {
                app.sidebar.ensure_lan_scanned();
            }
        }
        // External navigation resets the column view; navigation that comes
        // from inside the column view (folder selection) must not.
        let internal = self.column_nav.replace(false);
        if !internal && self.column_mode.get() {
            self.sync_column_root();
        }
        self.restore_selection.borrow_mut().clear();
        self.subfolder_search_on.set(false);
        self.search_busy.set(false);
        self.search_generation
            .set(self.search_generation.get().wrapping_add(1));
        let _ = self.selection.unselect_all();
        self.rebuild_crumbs();
        self.update_columns();
        self.update_nav_buttons();
        self.update_search_for_location();
        self.setup_monitor();
        self.load_current();
        self.notify_tab_changed();
    }

    pub fn go_back(self: &Rc<Self>) {
        let Some(prev) = self.back.borrow_mut().pop() else {
            return;
        };
        let cur = self.current_location();
        let mut fwd = self.forward.borrow_mut();
        fwd.push(cur.clone());
        if fwd.len() > 100 {
            fwd.remove(0);
        }
        drop(fwd);
        let select = reveal_target(&prev, &cur);
        self.enter_location(prev);
        if let Some(p) = select {
            *self.restore_selection.borrow_mut() = vec![p];
        }
    }

    pub fn go_forward(self: &Rc<Self>) {
        let Some(next) = self.forward.borrow_mut().pop() else {
            return;
        };
        let cur = self.current_location();
        let mut back = self.back.borrow_mut();
        back.push(cur.clone());
        if back.len() > 100 {
            back.remove(0);
        }
        drop(back);
        let select = reveal_target(&next, &cur);
        self.enter_location(next);
        if let Some(p) = select {
            *self.restore_selection.borrow_mut() = vec![p];
        }
    }

    pub fn go_up(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let Some(dir) = self.current_dir() else {
            return;
        };
        let Some(parent) = dir.parent().map(|p| p.to_path_buf()) else {
            return;
        };
        self.navigate(Location::Local(parent), true);
        // Select the folder we came from once the parent listing arrives.
        *self.restore_selection.borrow_mut() = vec![dir];
    }

    /// Reload the current directory (or re-run an active subfolder search).
    /// Rebuild the column headers and reload so optional columns appear.
    pub fn reload_columns(self: &Rc<Self>) {
        self.update_columns();
        self.reload();
    }

    pub fn root_grab_focus(&self) {
        self.root.grab_focus();
    }

    pub fn reload(self: &Rc<Self>) {
        if self.location.borrow().is_overview_page() {
            self.load_current();
            return;
        }
        if self.column_mode.get() {
            self.column_view.set_show_hidden(self.show_hidden_flag());
            self.column_view.reload();
        }
        if self.search_open.get()
            && self.subfolders.is_active()
            && !self.is_trash()
            && !self.filter_state.query.borrow().is_empty()
        {
            if let Location::Local(dir) = self.current_location() {
                let gen = self.search_generation.get().wrapping_add(1);
                self.search_generation.set(gen);
                self.search_busy.set(true);
                let q = self.filter_state.query.borrow().clone();
                self.schedule_search(gen, dir, q);
                self.update_status();
                return;
            }
        }
        if self.restore_selection.borrow().is_empty() {
            let picked = self.selected_paths();
            if !picked.is_empty() {
                *self.restore_selection.borrow_mut() = picked;
            }
        }
        self.load_current();
    }

    pub fn refresh_with_selection(self: &Rc<Self>, select: Option<PathBuf>) {
        if let Some(p) = select {
            *self.restore_selection.borrow_mut() = vec![p];
        }
        self.reload();
    }

    fn load_current(self: &Rc<Self>) {
        let loc = self.current_location();
        let show_hidden = self.show_hidden_flag();
        let gen = self.generation.get().wrapping_add(1);
        self.generation.set(gen);
        *self.load_error.borrow_mut() = None;
        if loc.is_overview_page() {
            self.loading.set(false);
            self.store.remove_all();
            self.free_space.set(None);
            if loc.is_network() {
                self.network_page.refresh();
            } else {
                self.overview.refresh();
            }
            self.refresh_ui_state();
            self.notify_tab_changed();
            return;
        }
        self.loading.set(true);
        self.update_status();
        self.update_view_page();

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = match &loc {
                Location::Local(p) => model::load_directory(p, show_hidden),
                Location::Trash => model::load_trash(show_hidden),
                Location::Computer | Location::Network => Ok(Vec::new()),
            };
            let _ = tx.send((gen, res));
        });

        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(15), move || match rx.try_recv() {
            Ok((gen, res)) => {
                if let Some(b) = weak.upgrade() {
                    b.finish_dir_load(gen, res);
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(b) = weak.upgrade() {
                    b.finish_dir_load(gen, Err(String::new()));
                }
                glib::ControlFlow::Break
            }
        });
    }

    fn finish_dir_load(self: &Rc<Self>, gen: u64, res: Result<Vec<FileData>, String>) {
        if gen != self.generation.get() {
            return;
        }
        match res {
            Ok(items) => {
                *self.load_error.borrow_mut() = None;
                let objs: Vec<BoxedAnyObject> = items.into_iter().map(model::pack).collect();
                self.store.remove_all();
                self.store.splice(0, 0, &objs);
                let space = match &*self.location.borrow() {
                    Location::Local(dir) => model::free_space_bytes(dir),
                    Location::Trash | Location::Computer | Location::Network => None,
                };
                self.free_space.set(space);
                self.filter.changed(gtk::FilterChange::Different);
                self.sorter.changed(gtk::SorterChange::Different);

                // Restore pending selection (new item, "go up" folder, ...).
                self.select_restored();
            }
            Err(err) => {
                self.store.remove_all();
                self.restore_selection.borrow_mut().clear();
                self.free_space.set(None);
                let msg = if err.is_empty() {
                    i18n::tr("loading_failed").to_string()
                } else {
                    err
                };
                *self.load_error.borrow_mut() = Some(msg);
            }
        }
        self.loading.set(false);
        self.refresh_ui_state();
        if self.load_error.borrow().is_none() {
            self.focus_after_load();
        }
        self.notify_tab_changed();
    }

    fn setup_monitor(self: &Rc<Self>) {
        if let Some(old) = self.monitor.borrow_mut().take() {
            old.cancel();
        }
        let loc = self.current_location();
        let file = match &loc {
            Location::Local(p) => gio::File::for_path(p),
            Location::Trash => gio::File::for_uri("trash:///"),
            Location::Computer | Location::Network => return,
        };
        let Ok(monitor) =
            file.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, None::<&gio::Cancellable>)
        else {
            return;
        };
        let weak = Rc::downgrade(self);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(b) = weak.upgrade() {
                b.schedule_monitor_reload();
            }
        });
        *self.monitor.borrow_mut() = Some(monitor);
    }

    fn schedule_monitor_reload(self: &Rc<Self>) {
        let gen = self.monitor_gen.get().wrapping_add(1);
        self.monitor_gen.set(gen);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(260), move || {
            let Some(b) = weak.upgrade() else { return };
            if b.monitor_gen.get() != gen {
                return;
            }
            b.reload();
        });
    }

    fn scroll_to_pos(&self, pos: u32) {
        self.list_view
            .scroll_to(pos, gtk::ListScrollFlags::NONE, None);
        self.grid_view
            .scroll_to(pos, gtk::ListScrollFlags::NONE, None);
    }

    fn focus_content(&self) {
        match self.content_stack.visible_child_name().as_deref() {
            Some("list") => {
                let _ = self.list_view.grab_focus();
            }
            Some("grid") => {
                let _ = self.grid_view.grab_focus();
            }
            _ => {}
        }
    }

    fn select_restored(&self) {
        let wanted: Vec<PathBuf> = self.restore_selection.borrow_mut().drain(..).collect();
        if wanted.is_empty() {
            return;
        }
        let n = self.selection.n_items();
        let mut first: Option<u32> = None;
        for pos in 0..n {
            if let Some(obj) = self.selection.item(pos) {
                if let Some(d) = model::unpack(&obj) {
                    if wanted.iter().any(|w| w == &d.path) {
                        if first.is_none() {
                            first = Some(pos);
                        }
                        self.selection.select_item(pos, false);
                    }
                }
            }
        }
        if let Some(pos) = first {
            self.scroll_to_pos(pos);
        }
    }

    fn focus_after_load(self: &Rc<Self>) {
        self.focus_after_load_retry(0);
    }

    fn focus_after_load_retry(self: &Rc<Self>, attempt: u32) {
        if let Some(app) = self.app.upgrade() {
            if let Some(focus) = gtk::prelude::GtkWindowExt::focus(&app.window) {
                let mut w = focus;
                loop {
                    if w.is_mapped() && (w.is::<gtk::Editable>() || w.is::<gtk::Text>()) {
                        return;
                    }
                    match w.parent() {
                        Some(p) => w = p,
                        None => break,
                    }
                }
            }
        }
        if self.content_stack.is_mapped() {
            self.focus_content();
            return;
        }
        if attempt < 40 {
            let weak = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_millis(50), move || {
                if let Some(b) = weak.upgrade() {
                    b.focus_after_load_retry(attempt + 1);
                }
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Search (local filter + debounced recursive filename search)
// ---------------------------------------------------------------------------

impl Browser {
    pub fn open_search(self: &Rc<Self>, prefill: Option<&str>) {
        if self.location.borrow().is_overview_page() {
            return;
        }
        self.search_open.set(true);
        // Start from the user's preference ("also search subfolders").
        if let Some(app) = self.app.upgrade() {
            let default_sub = app.search_subfolders.get();
            if self.subfolders.is_active() != default_sub {
                self.subfolders.set_active(default_sub);
            }
        }
        self.search_revealer.set_reveal_child(true);
        self.syncing_search.set(true);
        self.search_btn.set_active(true);
        self.syncing_search.set(false);
        if let Some(text) = prefill {
            self.suppress_search_change.set(true);
            self.search_entry.set_text(text);
            self.suppress_search_change.set(false);
            self.search_entry.set_position(-1);
            self.on_search_text_changed();
        }
        self.search_entry.grab_focus();
    }

    pub fn toggle_search_focus(self: &Rc<Self>) {
        if self.column_mode.get() || self.location.borrow().is_overview_page() {
            return;
        }
        if self.search_open.get() {
            let len = self.search_entry.text().chars().count() as i32;
            self.search_entry.select_region(0, len);
            self.search_entry.grab_focus();
        } else {
            self.open_search(None);
        }
    }

    /// Close the search bar. Clears the filter; if recursive results were
    /// being shown the plain directory listing is loaded again.
    pub fn close_search(self: &Rc<Self>, reload: bool, focus: bool) {
        let was_open = self.search_open.replace(false);
        let query_empty = self.filter_state.query.borrow().is_empty();
        let had_results = self.subfolder_search_on.replace(false);
        if !was_open && query_empty && !had_results {
            return;
        }
        self.search_generation
            .set(self.search_generation.get().wrapping_add(1));
        self.search_busy.set(false);
        self.filter_state.query.borrow_mut().clear();
        self.suppress_search_change.set(true);
        self.search_entry.set_text("");
        self.suppress_search_change.set(false);
        self.search_revealer.set_reveal_child(false);
        self.syncing_search.set(true);
        self.search_btn.set_active(false);
        self.syncing_search.set(false);
        self.update_sort_header();
        if had_results && reload {
            self.load_current();
        } else {
            self.filter.changed(gtk::FilterChange::Different);
            self.refresh_ui_state();
        }
        self.notify_tab_changed();
        if focus {
            self.focus_content();
        }
    }

    fn on_search_text_changed(self: &Rc<Self>) {
        if self.suppress_search_change.get() {
            return;
        }
        let raw = self.search_entry.text().to_string();
        let q = model::normalize_search(&raw);
        *self.filter_state.query.borrow_mut() = q.clone();
        let had_results = self.subfolder_search_on.get();
        if q.is_empty() {
            self.search_generation
                .set(self.search_generation.get().wrapping_add(1));
            self.search_busy.set(false);
            self.subfolder_search_on.set(false);
            self.filter.changed(gtk::FilterChange::Different);
            self.update_sort_header();
            if had_results {
                self.load_current();
            } else {
                self.refresh_ui_state();
            }
            self.notify_tab_changed();
            return;
        }

        let gen = self.search_generation.get().wrapping_add(1);
        self.search_generation.set(gen);
        self.filter.changed(gtk::FilterChange::Different);
        self.refresh_ui_state();

        let can_sub = self.search_open.get() && self.subfolders.is_active() && !self.is_trash();
        match (can_sub, self.current_location()) {
            (true, Location::Local(dir)) => {
                self.search_busy.set(true);
                self.schedule_search(gen, dir, q);
                self.update_status();
            }
            _ => {
                self.search_busy.set(false);
                if had_results {
                    self.subfolder_search_on.set(false);
                    self.update_sort_header();
                    self.load_current();
                    self.notify_tab_changed();
                } else {
                    self.update_status();
                }
            }
        }
    }

    fn on_subfolders_toggled(self: &Rc<Self>) {
        self.update_search_for_location();
        let q = self.filter_state.query.borrow().clone();
        if self.subfolders.is_active() && !self.is_trash() {
            if q.is_empty() {
                return;
            }
            if let Location::Local(dir) = self.current_location() {
                let gen = self.search_generation.get().wrapping_add(1);
                self.search_generation.set(gen);
                self.search_busy.set(true);
                self.schedule_search(gen, dir, q);
                self.update_status();
            }
        } else {
            self.search_generation
                .set(self.search_generation.get().wrapping_add(1));
            self.search_busy.set(false);
            let had = self.subfolder_search_on.replace(false);
            self.update_sort_header();
            if had {
                self.load_current();
            } else {
                self.update_status();
            }
            self.notify_tab_changed();
        }
    }

    fn schedule_search(self: &Rc<Self>, gen: u64, dir: PathBuf, query: String) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(
            Duration::from_millis(SEARCH_DEBOUNCE_MS),
            move || {
                let Some(b) = weak.upgrade() else { return };
                if b.search_generation.get() != gen || !b.search_open.get() {
                    return;
                }
                let show_hidden = b.show_hidden_flag();
                let (tx, rx) = mpsc::channel();
                let q = query.clone();
                let d = dir.clone();
                std::thread::spawn(move || {
                    let (items, truncated) =
                        model::search_directory(&d, &q, show_hidden, SEARCH_LIMIT);
                    let _ = tx.send((gen, items, truncated));
                });
                let weak_poll = Rc::downgrade(&b);
                glib::timeout_add_local(Duration::from_millis(25), move || {
                    match rx.try_recv() {
                        Ok((gen, items, truncated)) => {
                            if let Some(b) = weak_poll.upgrade() {
                                b.finish_search(gen, items, truncated);
                            }
                            glib::ControlFlow::Break
                        }
                        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
                    }
                });
            },
        );
    }

    fn finish_search(self: &Rc<Self>, gen: u64, items: Vec<FileData>, truncated: bool) {
        if gen != self.search_generation.get() || !self.search_open.get() {
            return;
        }
        if self.filter_state.query.borrow().is_empty() {
            return;
        }
        self.search_busy.set(false);
        self.subfolder_search_on.set(true);
        self.search_truncated.set(truncated);
        let objs: Vec<BoxedAnyObject> = items.into_iter().map(model::pack).collect();
        self.store.remove_all();
        self.store.splice(0, 0, &objs);
        self.filter.changed(gtk::FilterChange::Different);
        self.sorter.changed(gtk::SorterChange::Different);
        self.select_restored();
        self.update_sort_header();
        self.refresh_ui_state();
        self.notify_tab_changed();
        if truncated {
            if let Some(app) = self.app.upgrade() {
                app.toast(&format!(
                    "{}: {}",
                    i18n::tr("search"),
                    i18n::search_truncated_note(SEARCH_LIMIT)
                ));
            }
        }
    }

    fn activate_search_result(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        if self.selection.n_items() == 0 {
            return;
        }
        let n = self.selected().len();
        if n == 1 {
            self.open_selected(false);
        } else if n == 0 {
            self.selection.select_item(0, true);
            self.scroll_to_pos(0);
        }
    }

    pub fn type_ahead(self: &Rc<Self>, ch: char) {
        if self.location.borrow().is_overview_page() {
            return;
        }
        if self.column_mode.get() {
            self.column_view.type_ahead(ch);
            return;
        }
        let mut text = if self.search_open.get() {
            self.search_entry.text().to_string()
        } else {
            String::new()
        };
        text.push(ch);
        if !self.search_open.get() {
            self.open_search(Some(&text));
        } else {
            self.suppress_search_change.set(true);
            self.search_entry.set_text(&text);
            self.suppress_search_change.set(false);
            self.search_entry.grab_focus();
            self.search_entry.set_position(-1);
            self.on_search_text_changed();
        }
    }

    /// Escape handling when keyboard focus is not inside a text field.
    /// Move keyboard focus from the search entry into the result view,
    /// selecting the first row when nothing is selected yet.
    fn focus_results(self: &Rc<Self>) -> bool {
        let n = self.selection.n_items();
        if n == 0 {
            return false;
        }
        let grid = self.grid_mode.get();
        if self.selection.selection().is_empty() {
            self.selection.select_item(0, true);
            self.scroll_to_pos(0);
        }
        if grid {
            let _ = self.grid_view.grab_focus();
        } else {
            let _ = self.list_view.grab_focus();
        }
        true
    }

    pub fn handle_escape(self: &Rc<Self>) -> bool {
        if self.crumb_stack.visible_child_name().as_deref() == Some("location") {
            self.cancel_location_edit();
            return true;
        }
        if self.search_open.get() {
            self.close_search(true, true);
            return true;
        }
        false
    }
}

// ---------------------------------------------------------------------------
// View / sort / status updates
// ---------------------------------------------------------------------------

impl Browser {
    fn refresh_ui_state(&self) {
        self.update_view_page();
        self.update_status();
        self.update_preview();
        if let Some(app) = self.app.upgrade() {
            app.update_actions();
        }
    }

    /// Rebuild the "This PC" / local-network pages after device, mount or LAN
    /// discovery changes, including the split-view companion panel.
    pub fn refresh_overview(self: &Rc<Self>) {
        if self.is_computer() {
            self.overview.refresh();
            self.update_status();
        } else if self.is_network() {
            self.network_page.refresh();
            self.update_status();
        }
        if let Some(c) = self.companion() {
            c.refresh_overview();
        }
    }

    fn update_view_page(&self) {
        if self.is_computer() {
            self.content_stack.set_visible_child_name("overview");
            self.column_header.set_visible(false);
            return;
        }
        if self.is_network() {
            self.content_stack.set_visible_child_name("network");
            self.column_header.set_visible(false);
            return;
        }
        if self.column_mode.get() {
            // The column view loads and shows its own state.
            self.content_stack.set_visible_child_name("columns");
            self.column_header.set_visible(false);
            return;
        }
        if self.loading.get() {
            self.content_stack.set_visible_child_name("loading");
            self.column_header.set_visible(false);
            return;
        }
        if let Some(err) = self.load_error.borrow().clone() {
            self.status_page.set_icon_name(Some("dialog-error-symbolic"));
            self.status_page.set_title(i18n::tr("loading_failed"));
            self.status_page.set_description(Some(&err));
            self.content_stack.set_visible_child_name("status");
            self.column_header.set_visible(false);
            return;
        }
        let visible = self.selection.n_items();
        let total = self.store.n_items();
        if visible == 0 {
            if total == 0 {
                if self.is_trash() {
                    self.status_page.set_icon_name(Some("user-trash-symbolic"));
                    self.status_page.set_title(i18n::tr("trash_empty"));
                    self.status_page
                        .set_description(Some(i18n::tr("trash_empty_body")));
                } else {
                    self.status_page.set_icon_name(Some("folder-symbolic"));
                    self.status_page.set_title(i18n::tr("empty_folder"));
                    self.status_page
                        .set_description(Some(i18n::tr("empty_folder_body")));
                }
            } else {
                self.status_page.set_icon_name(Some("system-search-symbolic"));
                self.status_page.set_title(i18n::tr("no_results"));
                self.status_page
                    .set_description(Some(i18n::tr("no_results_body")));
            }
            self.content_stack.set_visible_child_name("status");
            self.column_header.set_visible(false);
        } else {
            let grid = self.grid_mode.get();
            self.content_stack
                .set_visible_child_name(if grid { "grid" } else { "list" });
            self.column_header.set_visible(!grid);
        }
    }

    fn update_status(&self) {
        if self.is_computer() {
            self.status_label
                .set_text(&i18n::devices_count(self.overview.device_count()));
            self.space_label.set_text("");
            self.space_label.set_visible(false);
            return;
        }
        if self.is_network() {
            let status = self
                .app
                .upgrade()
                .map(|app| app.sidebar.lan_state().status_text())
                .unwrap_or_default();
            self.status_label.set_text(&status);
            self.space_label.set_text("");
            self.space_label.set_visible(false);
            return;
        }
        let visible = self.selection.n_items() as usize;
        let total = self.store.n_items() as usize;
        let selected = self.selected();
        let text = if self.loading.get() {
            format!("{}…", i18n::loading_folder_name())
        } else if self.search_busy.get() {
            i18n::searching_status().to_string()
        } else if !selected.is_empty() {
            let bytes: u64 = selected.iter().map(|d| d.size).sum();
            let details = i18n::selected_details(selected.len(), &model::format_size(bytes));
            if self.subfolder_search_on.get() {
                format!("{} · {details}", i18n::n_results(visible))
            } else {
                details
            }
        } else if self.is_trash() {
            i18n::trash_count(total)
        } else if self.subfolder_search_on.get() {
            if self.search_truncated.get() {
                format!(
                    "{} ({})",
                    i18n::n_results(visible),
                    i18n::search_truncated_note(SEARCH_LIMIT)
                )
            } else {
                i18n::n_results(visible)
            }
        } else if self.search_open.get() && !self.filter_state.query.borrow().is_empty() {
            i18n::n_of_m(visible, total)
        } else {
            i18n::n_items(total)
        };
        self.status_label.set_text(&text);
        match self.free_space.get() {
            Some(bytes) if !self.is_trash() => {
                self.space_label
                    .set_text(&i18n::free_space(&model::format_size(bytes)));
                self.space_label.set_visible(true);
            }
            _ => {
                self.space_label.set_text("");
                self.space_label.set_visible(false);
            }
        }
    }

    fn update_preview(&self) {
        self.preview.update(&self.selected());
    }

    pub fn sync_preview(&self, on: bool) {
        self.preview_revealer.set_reveal_child(on);
        let w = self.content_row.width();
        if w > 0 {
            let target = if on { (w - PREVIEW_WIDTH).max(0) } else { w };
            self.content_row.set_position(target);
        }
        if on {
            self.update_preview();
        }
    }

    pub fn set_view(&self, mode: ViewMode) {
        self.grid_mode.set(mode == ViewMode::Grid);
        self.column_mode.set(mode == ViewMode::Columns);
        match mode {
            ViewMode::Grid => {
                self.view_btn.set_icon_name("view-list-symbolic");
                self.view_btn.set_tooltip_text(Some(&format!(
                    "{} (Ctrl+1)",
                    i18n::tr("view_switch_to_list")
                )));
            }
            ViewMode::List => {
                self.view_btn.set_icon_name("view-grid-symbolic");
                self.view_btn.set_tooltip_text(Some(&format!(
                    "{} (Ctrl+2)",
                    i18n::tr("view_switch_to_grid")
                )));
            }
            ViewMode::Columns => {
                // The header button keeps toggling between list and icon
                // view; columns are reached via the menu, Ctrl+3 or prefs.
                self.view_btn.set_icon_name("view-grid-symbolic");
                self.view_btn.set_tooltip_text(Some(&format!(
                    "{} (Ctrl+2)",
                    i18n::tr("view_switch_to_grid")
                )));
            }
        }
        self.search_btn.set_sensitive(
            mode != ViewMode::Columns && !self.location.borrow().is_overview_page(),
        );
        if self.column_mode.get() {
            self.sync_column_root();
        }
        if let Some(c) = self.companion.borrow().as_ref() {
            c.set_view(mode);
        }
        self.update_view_page();
    }

    pub fn set_sort(&self, sort: SortState) {
        self.sort_cell.set(sort);
        self.sorter.changed(gtk::SorterChange::Different);
        self.update_sort_header();
        self.update_status();
        self.column_view.set_sort(sort);
        if let Some(c) = self.companion.borrow().as_ref() {
            c.set_sort(sort);
        }
    }

    pub fn set_single_click(&self, on: bool) {
        self.list_view.set_single_click_activate(on);
        self.grid_view.set_single_click_activate(on);
        if let Some(c) = self.companion.borrow().as_ref() {
            c.set_single_click(on);
        }
    }

    // -----------------------------------------------------------------------
    // Split view (second panel, F8)
    // -----------------------------------------------------------------------

    /// Open or close the second panel in this tab.
    pub fn set_split(self: &Rc<Self>, on: bool) {
        if self.split_on.get() == on {
            return;
        }
        if on {
            self.open_companion();
        } else {
            self.close_companion();
        }
    }

    fn open_companion(self: &Rc<Self>) {
        let Some(app) = self.app.upgrade() else { return };
        let loc = self.current_location();
        let companion = Browser::new(&app, loc);
        companion.start();
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.add_css_class("parvaz-companion");
        // Tag the whole companion (header included) so clicks and keyboard
        // focus inside it mark it as the panel being worked in.
        unsafe {
            container.set_data("parvaz-browser", Rc::downgrade(&companion));
        }
        {
            let gesture = gtk::GestureClick::new();
            gesture.set_button(0);
            gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
            let weak_app2 = Rc::downgrade(&app);
            let weak_self = Rc::downgrade(&companion);
            gesture.connect_pressed(move |_, _, _, _| {
                if let (Some(app), Some(b)) = (weak_app2.upgrade(), weak_self.upgrade()) {
                    app.set_control_browser(b);
                }
            });
            container.add_controller(gesture);
        }
        container.append(&companion.header);
        container.append(&companion.root);
        *self.companion.borrow_mut() = Some(companion);
        self.split_row.set_end_child(Some(&container));
        let w = self.split_row.width();
        if w > 0 {
            self.split_row.set_position(w / 2);
        }
        self.split_on.set(true);
    }

    fn close_companion(&self) {
        self.split_row.set_end_child(None::<&gtk::Widget>);
        *self.companion.borrow_mut() = None;
        self.split_on.set(false);
        if let Some(app) = self.app.upgrade() {
            app.update_actions();
        }
    }

    /// The open companion panel, if any.
    pub fn companion(&self) -> Option<Rc<Browser>> {
        self.companion.borrow().clone()
    }

    /// True while the second panel is open.
    pub fn is_split(&self) -> bool {
        self.split_on.get()
    }

    /// Reload this listing and the companion panel's.
    pub fn reload_related(self: &Rc<Self>) {
        self.reload();
        if let Some(c) = self.companion() {
            c.reload();
        }
    }

    // -----------------------------------------------------------------------
    // Column view integration
    // -----------------------------------------------------------------------

    /// Point the column view at the current location (the Trash has no
    /// column listing, so it gets the placeholder instead).
    fn sync_column_root(&self) {
        match self.current_location() {
            Location::Local(dir) => self.column_view.set_root(Some(&dir)),
            Location::Trash | Location::Computer | Location::Network => {
                self.column_view.set_root(None)
            }
        }
    }

    /// Called by the column view when a folder is selected there: the
    /// location follows the deepest selection, but the columns themselves
    /// are left untouched.
    pub(crate) fn column_folder_selected(self: &Rc<Self>, path: PathBuf) {
        self.column_nav.set(true);
        self.navigate(Location::Local(path), true);
    }

    /// Called by the column view whenever its selection changes.
    pub(crate) fn column_selection_changed(self: &Rc<Self>) {
        self.refresh_ui_state();
        self.notify_tab_changed();
    }

    /// True when `path` sits on the clipboard as a cut.
    pub(crate) fn is_cut_path(&self, path: &Path) -> bool {
        self.app
            .upgrade()
            .and_then(|a| a.clip())
            .map(|c| c.cut && c.paths.iter().any(|p| p == path))
            .unwrap_or(false)
    }

    /// Open the Properties window for the selection (or the current folder
    /// when nothing is selected).
    pub fn show_properties(self: &Rc<Self>) {
        let Some(app) = self.app.upgrade() else { return };
        let sel = self.selected();
        if !sel.is_empty() {
            crate::properties::show(&app, &sel);
            return;
        }
        if let Some(dir) = self.current_dir() {
            let d = model::build_local(dir.clone(), model::folder_name(&dir), String::new());
            crate::properties::show(&app, &[d]);
        }
    }

    fn update_columns(self: &Rc<Self>) {
        while let Some(child) = self.column_header.first_child() {
            self.column_header.remove(&child);
        }
        self.headers.borrow_mut().clear();
        let trash = self.is_trash();
        // (sort column, label, fixed width (0 = expand), xalign, expand)
        let specs: Vec<(SortColumn, &'static str, i32, f32, bool)> = if trash {
            vec![
                (SortColumn::Name, i18n::tr("col_name"), 0, 0.0, true),
                (SortColumn::Type, i18n::tr("col_original"), W_LOC, 0.0, false),
                (SortColumn::Size, i18n::tr("col_size"), W_SIZE, 1.0, false),
                (SortColumn::Modified, i18n::tr("col_modified"), W_MOD, 0.0, false),
            ]
        } else {
            vec![
                (SortColumn::Name, i18n::tr("col_name"), 0, 0.0, true),
                (SortColumn::Size, i18n::tr("col_size"), W_SIZE, 1.0, false),
                (SortColumn::Type, i18n::tr("col_type"), W_TYPE, 0.0, false),
                (SortColumn::Modified, i18n::tr("col_modified"), W_MOD, 0.0, false),
            ]
        };
        let mut headers = Vec::new();
        for (col, text, width, xalign, expand) in specs {
            let button = gtk::Button::new();
            button.set_can_focus(false);
            button.add_css_class("flat");
            button.add_css_class("parvaz-col-btn");
            if expand {
                button.set_hexpand(true);
                button.set_halign(gtk::Align::Fill);
            } else {
                button.set_width_request(width);
                button.set_hexpand(false);
            }
            let label = gtk::Label::new(Some(text));
            label.set_xalign(xalign);
            label.set_hexpand(true);
            label.set_halign(gtk::Align::Fill);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(1);
            let arrow = gtk::Image::new();
            arrow.set_pixel_size(14);
            arrow.set_valign(gtk::Align::Center);
            arrow.set_visible(false);
            let content = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            content.append(&label);
            content.append(&arrow);
            button.set_child(Some(&content));
            {
                let weak = Rc::downgrade(self);
                button.connect_clicked(move |_| {
                    let Some(b) = weak.upgrade() else { return };
                    let Some(app) = b.app.upgrade() else { return };
                    let cur = app.sort_state.get();
                    let next = if cur.column == col {
                        SortState {
                            column: col,
                            desc: !cur.desc,
                            folders_first: cur.folders_first,
                        }
                    } else {
                        SortState {
                            column: col,
                            desc: false,
                            folders_first: cur.folders_first,
                        }
                    };
                    app.set_sort(next);
                });
            }
            self.column_header.append(&button);
            headers.push(SortHeader {
                col,
                button,
                arrow,
                label,
            });
        }
        *self.headers.borrow_mut() = headers;
        let extras = [
            (SHOW_PERMS.load(std::sync::atomic::Ordering::Relaxed), i18n::tr("col_permissions"), W_PERMS),
            (SHOW_OWNER.load(std::sync::atomic::Ordering::Relaxed), i18n::tr("col_owner"), W_OWNER),
            (SHOW_TAGS.load(std::sync::atomic::Ordering::Relaxed), i18n::tr("col_tags"), W_TAGS),
        ];
        for (on, text, width) in extras {
            if !on {
                continue;
            }
            let label = gtk::Label::new(Some(text));
            label.set_xalign(0.0);
            label.set_width_request(width);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars(1);
            label.add_css_class("parvaz-col-extra");
            label.set_margin_start(6);
            label.set_margin_end(6);
            self.column_header.append(&label);
        }
        self.apply_compact();
        self.update_sort_header();
    }

    /// Recompute whether the list is too narrow for all columns.
    pub fn update_compact(&self) {
        let Some(app) = self.app.upgrade() else { return };
        let win_w = app.window.width();
        if win_w <= 0 {
            return;
        }
        let side = if app.sidebar_on.get() { 192 } else { 0 };
        let prev = if app.preview_on.get() { PREVIEW_WIDTH } else { 0 };
        let compact = win_w - side - prev < 560;
        if self.compact.replace(compact) != compact {
            self.apply_compact();
        }
    }

    fn apply_compact(&self) {
        let compact = self.compact.get();
        {
            let headers = self.headers.borrow();
            for h in headers.iter().skip(2) {
                h.button.set_visible(!compact);
            }
        }
        for w in self.row_widgets.borrow().iter().filter_map(|w| w.upgrade()) {
            if let Ok(row) = w.downcast::<gtk::Box>() {
                set_row_compact(&row, compact);
            }
        }
    }

    fn update_sort_header(&self) {
        let cur = self.sort_cell.get();
        for h in self.headers.borrow().iter() {
            let active = h.col == cur.column;
            if active {
                h.button.add_css_class("active");
                h.arrow.set_visible(true);
                let icon = if cur.desc {
                    "pan-down-symbolic"
                } else {
                    "pan-up-symbolic"
                };
                h.arrow.set_icon_name(Some(icon));
            } else {
                h.button.remove_css_class("active");
                h.arrow.set_visible(false);
            }
            if h.col == SortColumn::Type && !self.is_trash() {
                if self.subfolder_search_on.get() {
                    h.label.set_text(i18n::tr("preview_location"));
                } else {
                    h.label.set_text(i18n::tr("col_type"));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Selection and opening
// ---------------------------------------------------------------------------

impl Browser {
    fn data_at(&self, pos: u32) -> Option<FileData> {
        let obj = self.selection.item(pos)?;
        model::unpack(&obj)
    }

    pub fn selected(&self) -> Vec<FileData> {
        if self.column_mode.get() {
            return self.column_view.selected();
        }
        let bitset = self.selection.selection();
        let mut out = Vec::new();
        if let Some((mut iter, first)) = gtk::BitsetIter::init_first(&bitset) {
            if let Some(d) = self.data_at(first) {
                out.push(d);
            }
            while let Some(pos) = iter.next() {
                if let Some(d) = self.data_at(pos) {
                    out.push(d);
                }
            }
        }
        out
    }

    fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected().into_iter().map(|d| d.path).collect()
    }

    fn model_len(&self) -> u32 {
        if self.column_mode.get() {
            // Positions are indices in the active column's sorted model.
            self.column_view.active_len()
        } else {
            self.selection.n_items()
        }
    }

    fn name_at(&self, pos: u32) -> Option<String> {
        if self.column_mode.get() {
            self.column_view.data_at(pos).map(|d| d.name)
        } else {
            self.data_at(pos).map(|d| d.name)
        }
    }

    /// Invert the selection in the current view.
    pub fn invert_selection(&self) {
        if self.column_mode.get() {
            self.column_view.invert_selection();
            return;
        }
        let n = self.selection.n_items();
        if n == 0 {
            return;
        }
        let selected = self.selection.selection();
        let all = gtk::Bitset::new_range(0, n);
        let unselected = all.copy();
        unselected.subtract(&selected);
        self.selection.set_selection(&unselected, &all);
    }

    /// Select every visible item whose name matches the glob pattern.
    pub fn select_pattern(&self, pattern: &str) -> usize {
        let n = self.model_len();
        let mut hits = Vec::new();
        for pos in 0..n {
            if let Some(name) = self.name_at(pos) {
                if crate::details::glob_match(pattern, &name) {
                    hits.push(pos);
                }
            }
        }
        if self.column_mode.get() {
            self.column_view.select_positions(&hits);
        } else {
            self.selection.unselect_all();
            for pos in &hits {
                self.selection.select_item(*pos, false);
            }
        }
        hits.len()
    }

    pub fn select_all(&self) {
        if self.column_mode.get() {
            self.column_view.select_all();
            return;
        }
        if self.selection.n_items() > 0 {
            let _ = self.selection.select_all();
        }
    }

    pub fn open_position(self: &Rc<Self>, pos: u32, new_tab: bool) {
        if let Some(d) = self.data_at(pos) {
            self.open_data(&d, new_tab);
        }
    }

    fn open_data(self: &Rc<Self>, d: &FileData, new_tab: bool) {
        if d.is_trash {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        if d.is_dir {
            let loc = Location::Local(d.path.clone());
            if new_tab {
                app.new_tab(loc);
            } else {
                self.navigate(loc, true);
            }
        } else {
            app.launch_path(&d.path);
        }
    }

    pub fn open_selected(self: &Rc<Self>, new_tab: bool) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        for d in &sel {
            if d.is_dir {
                self.open_data(d, new_tab);
                if !new_tab {
                    break;
                }
            } else {
                self.open_data(d, false);
            }
        }
    }

    /// Show the "Open With" chooser for the selected files (folders are
    /// ignored, since they open inside Parvaz).
    pub fn open_with_selected(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let files: Vec<PathBuf> = self
            .selected()
            .into_iter()
            .filter(|d| !d.is_dir)
            .map(|d| d.path)
            .collect();
        if files.is_empty() {
            if let Some(app) = self.app.upgrade() {
                app.toast(i18n::tr("select_file_first"));
            }
            return;
        }
        if let Some(app) = self.app.upgrade() {
            app.open_with(&files);
        }
    }
}

// ---------------------------------------------------------------------------
// Context menus
// ---------------------------------------------------------------------------

fn path_lexists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

pub(crate) fn read_row_position(w: &impl IsA<gtk::Widget>) -> u32 {
    unsafe {
        w.data::<Rc<Cell<u32>>>("parvaz-row-pos")
            .map(|p| (*p.as_ptr()).get())
            .unwrap_or(u32::MAX)
    }
}

fn bare_label(text: &str) -> &str {
    text.trim_end_matches('…').trim_end_matches("...").trim()
}

impl Browser {
    fn close_popover(&self) {
        if let Some(old) = self.popover.borrow_mut().take() {
            old.popdown();
            old.unparent();
        }
    }

    fn open_terminal_for_selection(self: &Rc<Self>) {
        let Some(app) = self.app.upgrade() else { return };
        let target = self
            .selected()
            .into_iter()
            .find(|d| d.is_dir && !d.is_trash)
            .map(|d| d.path)
            .or_else(|| self.current_dir());
        if let Some(dir) = target {
            app.open_terminal(&dir);
        }
    }

    fn open_terminal_here(self: &Rc<Self>) {
        let Some(app) = self.app.upgrade() else { return };
        if let Some(dir) = self.current_dir() {
            app.open_terminal(&dir);
        }
    }

    fn present_menu(
        self: &Rc<Self>,
        widget: &gtk::Widget,
        menu: gio::Menu,
        x: f64,
        y: f64,
    ) {
        self.close_popover();
        let popover = gtk::PopoverMenu::from_model(Some(&menu));
        popover.set_has_arrow(false);
        popover.add_css_class("parvaz-context-menu");

        // Row-scoped actions that need to look at the selection or directory.
        let group = gio::SimpleActionGroup::new();
        {
            let action = gio::SimpleAction::new("open-terminal", None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(b) = weak.upgrade() {
                    b.open_terminal_for_selection();
                }
            });
            group.add_action(&action);
        }
        {
            let action = gio::SimpleAction::new("open-terminal-here", None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(b) = weak.upgrade() {
                    b.open_terminal_here();
                }
            });
            group.add_action(&action);
        }
        {
            let action = gio::SimpleAction::new("pin", None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(b) = weak.upgrade() {
                    if let Some(app) = b.app.upgrade() {
                        if let Some(d) = b.selected().into_iter().find(|d| d.is_dir && !d.is_trash) {
                            app.add_bookmark(d.path);
                        }
                    }
                }
            });
            group.add_action(&action);
        }
        {
            let action = gio::SimpleAction::new("unpin", None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(b) = weak.upgrade() {
                    if let Some(app) = b.app.upgrade() {
                        if let Some(d) = b.selected().into_iter().find(|d| d.is_dir && !d.is_trash) {
                            app.remove_bookmark(&d.path);
                        }
                    }
                }
            });
            group.add_action(&action);
        }
        popover.insert_action_group("row", Some(&group));

        popover.set_parent(widget);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));

        let weak = Rc::downgrade(self);
        let pop_weak = popover.downgrade();
        popover.connect_closed(move |_| {
            if let Some(p) = pop_weak.upgrade() {
                if let Some(b) = weak.upgrade() {
                    let mut slot = b.popover.borrow_mut();
                    if slot.as_ref().map(|cur| cur.as_ptr()) == Some(p.as_ptr()) {
                        *slot = None;
                    }
                }
                // GtkPopoverMenu emits the item's action around the time the
                // popover closes; unparent on the next main-loop turn so the
                // activation isn't lost (which happens if the popover and its
                // buttons are destroyed synchronously here).
                glib::idle_add_local_once(move || {
                    if p.parent().is_some() {
                        p.unparent();
                    }
                });
            }
        });

        *self.popover.borrow_mut() = Some(popover.clone());
        popover.popup();
    }

    pub fn show_row_menu(self: &Rc<Self>, pos: u32, widget: &gtk::Widget, x: f64, y: f64) {
        if pos == u32::MAX {
            return;
        }
        if !self.selection.is_selected(pos) {
            self.selection.select_item(pos, true);
        }
        self.present_row_menu(widget, x, y);
    }

    /// Build and show the row context menu for the current selection. The
    /// selection is expected to be in place already (column rows select
    /// themselves before calling this).
    pub(crate) fn present_row_menu(self: &Rc<Self>, widget: &gtk::Widget, x: f64, y: f64) {
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let trash = self.is_trash();
        let n = sel.len();
        let any_dir = sel.iter().any(|d| d.is_dir);
        let any_file = sel.iter().any(|d| !d.is_dir);
        let menu = gio::Menu::new();

        if trash {
            menu.append(Some(i18n::tr("restore")), Some("win.restore"));
            menu.append(
                Some(i18n::tr("delete_permanently")),
                Some("win.delete"),
            );
            menu.append(Some(i18n::tr("properties")), Some("win.properties"));
            self.present_menu(widget, menu, x, y);
            return;
        }

        menu.append(Some(i18n::tr("open")), Some("win.open"));
        if any_file {
            menu.append(Some(i18n::tr("open_with")), Some("win.open-with"));
        }
        menu.append(Some(i18n::tr("open_new_tab")), Some("win.open-tab"));
        if any_dir {
            menu.append(
                Some(i18n::tr("open_terminal")),
                Some("row.open-terminal"),
            );
        }
        if n == 1 && any_dir {
            let pinned = self
                .app
                .upgrade()
                .map(|app| app.is_bookmarked(&sel[0].path))
                .unwrap_or(false);
            if pinned {
                menu.append(Some(i18n::tr("unpin_sidebar")), Some("row.unpin"));
            } else {
                menu.append(Some(i18n::tr("pin_sidebar")), Some("row.pin"));
            }
        }

        let section = gio::Menu::new();
        section.append(Some(i18n::tr("copy")), Some("win.copy"));
        section.append(Some(i18n::tr("cut")), Some("win.cut"));
        section.append(Some(i18n::tr("copy_path")), Some("win.copy-path"));
        section.append(Some(i18n::tr("duplicate")), Some("win.duplicate"));
        menu.append_section(None, &section);

        if n > 1 {
            menu.append(Some(i18n::tr("batch_rename")), Some("win.batch-rename"));
        }
        let section = gio::Menu::new();
        section.append(Some(i18n::tr("copy_to")), Some("win.copy-to"));
        section.append(Some(i18n::tr("move_to")), Some("win.move-to"));
        menu.append_section(None, &section);

        let archives = sel
            .iter()
            .filter(|d| !d.is_dir && crate::archive::kind_of(&d.name).is_some())
            .count();
        let section = gio::Menu::new();
        if archives > 0 {
            section.append(Some(i18n::tr("extract_here")), Some("win.extract"));
        }
        section.append(Some(i18n::tr("compress")), Some("win.compress"));
        menu.append_section(None, &section);

        let section = gio::Menu::new();
        if n == 1 {
            section.append(Some(i18n::tr("rename")), Some("win.rename"));
        }
        section.append(Some(i18n::tr("move_to_trash")), Some("win.trash"));
        section.append(
            Some(i18n::tr("delete_permanently")),
            Some("win.delete"),
        );
        menu.append_section(None, &section);

        let section = gio::Menu::new();
        section.append(Some(i18n::tr("properties")), Some("win.properties"));
        menu.append_section(None, &section);

        self.present_menu(widget, menu, x, y);
    }

    pub fn show_empty_menu(self: &Rc<Self>, widget: &gtk::Widget, x: f64, y: f64) {
        if self.location.borrow().is_overview_page() {
            return;
        }
        let menu = gio::Menu::new();
        if self.is_trash() {
            menu.append(Some(i18n::tr("empty_trash")), Some("win.empty-trash"));
            let section = gio::Menu::new();
            section.append(Some(i18n::tr("select_all")), Some("win.select-all"));
            section.append(Some(i18n::tr("refresh")), Some("win.refresh"));
            menu.append_section(None, &section);
        } else {
            menu.append(Some(i18n::tr("new_folder")), Some("win.new-folder"));
            menu.append(Some(i18n::tr("new_file")), Some("win.new-file"));
            menu.append(Some(i18n::tr("paste")), Some("win.paste"));
            menu.append(
                Some(i18n::tr("open_terminal")),
                Some("row.open-terminal-here"),
            );
            let section = gio::Menu::new();
            section.append(Some(i18n::tr("select_all")), Some("win.select-all"));
            section.append(Some(i18n::tr("refresh")), Some("win.refresh"));
            menu.append_section(None, &section);
        }
        self.present_menu(widget, menu, x, y);
    }
}

// ---------------------------------------------------------------------------
// Shared job runner
// ---------------------------------------------------------------------------

fn run_app_job<F>(
    app: &Rc<AppState>,
    title: &str,
    job: Job,
    select_after: Option<PathBuf>,
    on_success: F,
) where
    F: Fn(&Rc<AppState>) + 'static,
{
    run_app_job_tracked(app, title, job, select_after, None, on_success);
}

/// Like [`run_app_job`], but records the finished operation in the undo
/// history when `plan` is given.
fn run_app_job_tracked<F>(
    app: &Rc<AppState>,
    title: &str,
    job: Job,
    select_after: Option<PathBuf>,
    plan: Option<crate::undo::Plan>,
    on_success: F,
) where
    F: Fn(&Rc<AppState>) + 'static,
{
    let weak_app = Rc::downgrade(app);
    fileops::start_operation(&app.window, title, job, move |outcome| {
        let Some(app) = weak_app.upgrade() else {
            return;
        };
        if let Some(plan) = plan.as_ref() {
            if let Some(entry) = crate::undo::settle(plan) {
                app.record_undo(entry);
            }
        }
        if outcome.cancelled {
            app.toast(&i18n::op_cancelled());
            app.after_fs_change(None);
            return;
        }
        if let Some(err) = outcome.error.as_deref() {
            let body = if outcome.summary.is_empty() {
                err.to_string()
            } else {
                format!("{}\n{}", outcome.summary, err)
            };
            dialogs::error(&app.window, i18n::tr("operation_failed"), &body);
            app.after_fs_change(None);
            return;
        }
        if !outcome.summary.is_empty() {
            app.toast(&outcome.summary);
        }
        on_success(&app);
        app.after_fs_change(select_after.clone());
    });
}

// ---------------------------------------------------------------------------
// Clipboard, copy / cut / paste / duplicate
// ---------------------------------------------------------------------------

impl Browser {
    pub fn copy_selection(self: &Rc<Self>, cut: bool) {
        if self.is_trash() {
            return;
        }
        let paths = self.selected_paths();
        if paths.is_empty() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        app.set_clip_paths(&paths, cut);
        let msg = if cut {
            format!("{}: {}", i18n::tr("cut"), i18n::n_selected(paths.len()))
        } else {
            i18n::copied(paths.len())
        };
        app.toast(&msg);
        app.refresh_clip_views();
    }

    pub fn copy_paths(self: &Rc<Self>) {
        let sel = self.selected();
        let mut lines: Vec<String> = Vec::new();
        for d in &sel {
            let text = if d.is_trash {
                d.orig_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| d.location.clone())
            } else {
                d.path.to_string_lossy().to_string()
            };
            if !text.is_empty() {
                lines.push(text);
            }
        }
        if lines.is_empty() {
            if let Some(dir) = self.current_dir() {
                lines.push(dir.to_string_lossy().to_string());
            } else if self.is_trash() {
                lines.push("trash:///".to_string());
            }
        }
        if lines.is_empty() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        app.copy_text(&lines.join("\n"));
        app.toast(i18n::tr("path_copied"));
    }

    /// Re-apply the "cut" dimming style to all live rows after the clipboard
    /// changed, without rebuilding the views (keeps scroll position).
    pub fn rebind_views(&self) {
        let cut_paths: Vec<PathBuf> = match self.app.upgrade().and_then(|a| a.clip()) {
            Some(c) if c.cut => c.paths,
            _ => Vec::new(),
        };
        let mut reg = self.row_widgets.borrow_mut();
        reg.retain(|w| w.upgrade().is_some());
        for weak in reg.iter() {
            let Some(w) = weak.upgrade() else { continue };
            let pos = read_row_position(&w);
            let cut = if cut_paths.is_empty() || pos == u32::MAX {
                false
            } else {
                self.selection
                    .item(pos)
                    .and_then(|obj| model::unpack(&obj))
                    .map(|d| cut_paths.contains(&d.path))
                    .unwrap_or(false)
            };
            if cut {
                w.add_css_class("parvaz-cut");
            } else {
                w.remove_css_class("parvaz-cut");
            }
        }
    }

    pub fn paste_clipboard(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        let Some(dir) = self.current_dir() else { return };
        let Some(clip) = app.clip() else {
            app.toast(i18n::tr("clipboard_no_files"));
            return;
        };
        let cut = clip.cut;

        let mut sources: Vec<PathBuf> = Vec::new();
        for p in clip.paths {
            if path_lexists(&p) && !sources.contains(&p) {
                sources.push(p);
            }
        }
        if sources.is_empty() {
            app.toast(i18n::tr("clipboard_no_files"));
            return;
        }

        // Refuse to copy or move a folder into itself or a descendant.
        for src in &sources {
            let is_dir = std::fs::symlink_metadata(src)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            if is_dir && dir.starts_with(src) {
                app.toast(i18n::tr("copy_into_self"));
                return;
            }
        }

        // Plan every destination first.
        let mut reserved: Vec<PathBuf> = Vec::new();
        // (source, destination, is_conflict)
        let mut planned: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
        let mut first_dest: Option<PathBuf> = None;

        for src in &sources {
            let Some(name) = src.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            let is_dir = std::fs::symlink_metadata(src)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            let same_dir = src.parent() == Some(dir.as_path());
            if cut && same_dir {
                // Cutting and pasting into the same folder is a no-op.
                continue;
            }
            let target = dir.join(&name);
            let exists = path_lexists(&target);
            let (dest, conflict) = if !exists {
                if reserved.contains(&target) {
                    let alt = unique_target_name(&dir, &name, is_dir, &reserved);
                    (dir.join(alt), false)
                } else {
                    (target, false)
                }
            } else if !cut && same_dir {
                // Duplicating within the same folder: pick a fresh name silently.
                let alt = unique_target_name(&dir, &name, is_dir, &reserved);
                (dir.join(alt), false)
            } else {
                (target, true)
            };
            reserved.push(dest.clone());
            if !conflict && first_dest.is_none() {
                first_dest = Some(dest.clone());
            }
            planned.push((src.clone(), dest, conflict));
        }

        if planned.is_empty() {
            return;
        }
        let conflicts = planned.iter().filter(|p| p.2).count();
        if conflicts == 0 {
            let pairs: Vec<(PathBuf, PathBuf)> = planned
                .into_iter()
                .map(|(s, d, _)| (s, d))
                .collect();
            if first_dest.is_none() {
                first_dest = pairs.first().map(|p| p.1.clone());
            }
            launch_paste(&app, cut, pairs, first_dest);
            return;
        }

        let dialog = adw::MessageDialog::new(
            Some(&app.window),
            Some(i18n::tr("conflict_title")),
            Some(&i18n::conflict_body(conflicts)),
        );
        dialog.add_response("cancel", i18n::tr("cancel"));
        dialog.add_response("skip", i18n::tr("skip_existing"));
        dialog.add_response("replace", i18n::tr("replace"));
        dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("skip"));
        dialog.set_close_response("cancel");

        let weak_app = Rc::downgrade(&app);
        dialog.choose(None::<&gio::Cancellable>, move |response| {
            let Some(app) = weak_app.upgrade() else { return };
            if response != "skip" && response != "replace" {
                return;
            }
            let replace = response == "replace";
            let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut first = first_dest.clone();
            for (src, dest, conflict) in planned {
                if conflict && !replace {
                    continue;
                }
                if first.is_none() {
                    first = Some(dest.clone());
                }
                pairs.push((src, dest));
            }
            if pairs.is_empty() {
                return;
            }
            launch_paste(&app, cut, pairs, first);
        });
    }

    pub fn duplicate_selected(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut reserved: Vec<PathBuf> = Vec::new();
        let mut first_dest: Option<PathBuf> = None;
        for d in &sel {
            let Some(parent) = d.path.parent() else {
                continue;
            };
            let name = unique_target_name(parent, &d.name, d.is_dir, &reserved);
            let dest = parent.join(name);
            reserved.push(dest.clone());
            if first_dest.is_none() {
                first_dest = Some(dest.clone());
            }
            pairs.push((d.path.clone(), dest));
        }
        if pairs.is_empty() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        let plan = crate::undo::Plan::copy(&pairs);
        run_app_job_tracked(
            &app,
            bare_label(i18n::tr("duplicate")),
            Job::Copy { pairs },
            first_dest,
            Some(plan),
            |_| {},
        );
    }
}

// ---------------------------------------------------------------------------
// Batch rename, copy / move to folder
// ---------------------------------------------------------------------------

impl Browser {
    /// Open the batch rename window for the current multi-selection.
    pub fn batch_rename(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.len() < 2 {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        let items: Vec<(PathBuf, String)> = sel
            .iter()
            .map(|d| (d.path.clone(), d.name.clone()))
            .collect();
        let weak_app = Rc::downgrade(&app);
        let on_apply = Rc::new(move |pairs: Vec<(PathBuf, PathBuf)>| {
            let Some(app) = weak_app.upgrade() else { return };
            let select = pairs.first().map(|p| p.1.clone());
            let plan = crate::undo::Plan::move_(&pairs);
            run_app_job_tracked(
                &app,
                bare_label(i18n::tr("batch_rename")),
                Job::Rename { pairs },
                select,
                Some(plan),
                |_| {},
            );
        });
        crate::batchrename::show(&app.window, &items, on_apply);
    }

    /// Ask for a destination folder, then copy or move the selection there.
    pub fn copy_to(self: &Rc<Self>, move_it: bool) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let sources: Vec<PathBuf> = sel.iter().map(|d| d.path.clone()).collect();
        let Some(app) = self.app.upgrade() else { return };
        let dialog = gtk::FileDialog::new();
        dialog.set_title(i18n::tr(if move_it { "move_to" } else { "copy_to" }));
        dialog.set_modal(true);
        dialog.set_accept_label(Some(i18n::tr(if move_it {
            "move_here"
        } else {
            "copy_here"
        })));
        if let Some(dir) = self.current_dir() {
            dialog.set_initial_folder(Some(&gio::File::for_path(&dir)));
        }
        let weak_browser = Rc::downgrade(self);
        dialog.select_folder(
            Some(&app.window),
            None::<&gio::Cancellable>,
            move |res| {
                let Ok(file) = res else { return };
                let Some(dest) = file.path() else { return };
                let Some(b) = weak_browser.upgrade() else { return };
                b.launch_copy_or_move(sources.clone(), dest, move_it);
            },
        );
    }

    /// Plan destinations for `sources` inside `dest_dir` and run the copy or
    /// move job, asking about name collisions first.
    fn launch_copy_or_move(
        self: &Rc<Self>,
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        move_it: bool,
    ) {
        let Some(app) = self.app.upgrade() else { return };
        // Refuse to move a folder into itself or a descendant.
        for src in &sources {
            let is_dir = std::fs::symlink_metadata(src)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            if is_dir && dest_dir.starts_with(src) {
                app.toast(i18n::tr("copy_into_self"));
                return;
            }
        }

        let mut reserved: Vec<PathBuf> = Vec::new();
        // (source, destination, is_conflict)
        let mut planned: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
        let mut first_dest: Option<PathBuf> = None;

        for src in &sources {
            let Some(name) = src.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            let is_dir = std::fs::symlink_metadata(src)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            let same_dir = src.parent() == Some(dest_dir.as_path());
            if move_it && same_dir {
                // Moving into the same folder is a no-op.
                continue;
            }
            let target = dest_dir.join(&name);
            let exists = path_lexists(&target);
            let (dest, conflict) = if !exists {
                if reserved.contains(&target) {
                    let alt = unique_target_name(&dest_dir, &name, is_dir, &reserved);
                    (dest_dir.join(alt), false)
                } else {
                    (target, false)
                }
            } else if !move_it && same_dir {
                // Copying onto itself in the same folder: pick a fresh name.
                let alt = unique_target_name(&dest_dir, &name, is_dir, &reserved);
                (dest_dir.join(alt), false)
            } else {
                (target, true)
            };
            reserved.push(dest.clone());
            if !conflict && first_dest.is_none() {
                first_dest = Some(dest.clone());
            }
            planned.push((src.clone(), dest, conflict));
        }

        if planned.is_empty() {
            return;
        }
        let conflicts = planned.iter().filter(|p| p.2).count();
        if conflicts == 0 {
            let pairs: Vec<(PathBuf, PathBuf)> = planned
                .into_iter()
                .map(|(s, d, _)| (s, d))
                .collect();
            launch_paste(&app, move_it, pairs, first_dest);
            return;
        }

        let dialog = adw::MessageDialog::new(
            Some(&app.window),
            Some(i18n::tr("conflict_title")),
            Some(&i18n::conflict_body(conflicts)),
        );
        dialog.add_response("cancel", i18n::tr("cancel"));
        dialog.add_response("skip", i18n::tr("skip_existing"));
        dialog.add_response("replace", i18n::tr("replace"));
        dialog.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("skip"));
        dialog.set_close_response("cancel");

        let weak_app = Rc::downgrade(&app);
        dialog.choose(None::<&gio::Cancellable>, move |response| {
            let Some(app) = weak_app.upgrade() else { return };
            if response != "skip" && response != "replace" {
                return;
            }
            let replace = response == "replace";
            let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
            let mut first = first_dest.clone();
            for (src, dest, conflict) in planned {
                if conflict && !replace {
                    continue;
                }
                if first.is_none() {
                    first = Some(dest.clone());
                }
                pairs.push((src, dest));
            }
            if pairs.is_empty() {
                return;
            }
            launch_paste(&app, move_it, pairs, first);
        });
    }
}

fn launch_paste(
    app: &Rc<AppState>,
    cut: bool,
    pairs: Vec<(PathBuf, PathBuf)>,
    first_dest: Option<PathBuf>,
) {
    let plan = if cut {
        crate::undo::Plan::move_(&pairs)
    } else {
        crate::undo::Plan::copy(&pairs)
    };
    let (title, job) = if cut {
        (i18n::tr("cut"), Job::Move { pairs })
    } else {
        (i18n::tr("copy"), Job::Copy { pairs })
    };
    let select = first_dest;
    run_app_job_tracked(app, title, job, select, Some(plan), move |app| {
        if cut {
            if let Some(c) = app.clip() {
                if c.cut {
                    app.clear_clip();
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Trash, delete, restore
// ---------------------------------------------------------------------------

impl Browser {
    pub fn trash_selected(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = sel.into_iter().map(|d| d.path).collect();
        let Some(app) = self.app.upgrade() else { return };
        if app.config_snapshot().confirm_trash {
            let weak_app = Rc::downgrade(&app);
            let label = i18n::tr("move_to_trash");
            let title = bare_label(label).to_string();
            dialogs::confirm(
                &app.window,
                i18n::tr("trash_confirm_title"),
                i18n::tr("trash_confirm_body"),
                label,
                true,
                move || {
                    let Some(app) = weak_app.upgrade() else { return };
                    let plan = crate::undo::Plan::Trash(paths.clone());
                    run_app_job_tracked(&app, &title, Job::Trash { paths }, None, Some(plan), |_| {});
                },
            );
        } else {
            let plan = crate::undo::Plan::Trash(paths.clone());
            run_app_job_tracked(
                &app,
                bare_label(i18n::tr("move_to_trash")),
                Job::Trash { paths },
                None,
                Some(plan),
                |_| {},
            );
        }
    }

    pub fn delete_selected(self: &Rc<Self>) {
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        let weak_app = Rc::downgrade(&app);
        let label = i18n::tr("delete_permanently");
        let title = bare_label(label).to_string();
        if self.is_trash() {
            let uris: Vec<String> = sel
                .iter()
                .filter_map(|d| {
                    d.uri.clone().or_else(|| {
                        if d.path.as_os_str().is_empty() {
                            None
                        } else {
                            Some(gio::File::for_path(&d.path).uri().to_string())
                        }
                    })
                })
                .collect();
            if uris.is_empty() {
                return;
            }
            dialogs::confirm(
                &app.window,
                i18n::tr("delete_confirm_title"),
                i18n::tr("delete_confirm_body"),
                label,
                true,
                move || {
                    let Some(app) = weak_app.upgrade() else { return };
                    run_app_job(
                        &app,
                        &title,
                        Job::DeleteTrash { uris },
                        None,
                        |_| {},
                    );
                },
            );
        } else {
            let paths: Vec<PathBuf> = sel.into_iter().map(|d| d.path).collect();
            dialogs::confirm(
                &app.window,
                i18n::tr("delete_confirm_title"),
                i18n::tr("delete_confirm_body"),
                label,
                true,
                move || {
                    let Some(app) = weak_app.upgrade() else { return };
                    run_app_job(&app, &title, Job::Delete { paths }, None, |_| {});
                },
            );
        }
    }

    pub fn restore_selected(self: &Rc<Self>) {
        if !self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let home = glib::home_dir();
        let mut items: Vec<(String, PathBuf)> = Vec::new();
        for d in &sel {
            let Some(uri) = d.uri.clone() else { continue };
            let dest = d.orig_path.clone().unwrap_or_else(|| home.join(&d.name));
            if let Some(parent) = dest.parent() {
                if !parent.as_os_str().is_empty() && !parent.exists() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            items.push((uri, dest));
        }
        if items.is_empty() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        run_app_job(
            &app,
            i18n::tr("restore"),
            Job::Restore { items },
            None,
            |_| {},
        );
    }

    pub fn empty_trash(self: &Rc<Self>) {
        if !self.is_trash() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        let weak_app = Rc::downgrade(&app);
        let label = i18n::tr("empty_trash");
        let title = bare_label(label).to_string();
        dialogs::confirm(
            &app.window,
            i18n::tr("empty_trash_title"),
            i18n::tr("empty_trash_body"),
            label,
            true,
            move || {
                let Some(app) = weak_app.upgrade() else { return };
                run_app_job(&app, &title, Job::EmptyTrash, None, |_| {});
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Archives
// ---------------------------------------------------------------------------

fn unique_child(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let direct = dir.join(name);
    if !path_lexists(&direct) {
        return direct;
    }
    dir.join(unique_new_name(dir, name, is_dir))
}

impl Browser {
    /// Ask for a name, then create a ZIP archive of the selection in the
    /// current folder.
    pub fn compress_selected(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        let Some(dir) = self.current_dir() else { return };
        let Some(app) = self.app.upgrade() else { return };
        let names: Vec<String> = sel.iter().map(|d| d.name.clone()).collect();
        let folder_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let suggested = crate::archive::suggested_zip_name(
            &names,
            &folder_name,
            i18n::tr("archive_default"),
        );
        let initial = unique_child(&dir, &suggested, false)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(suggested);
        let sources: Vec<PathBuf> = sel.iter().map(|d| d.path.clone()).collect();
        let weak_app = Rc::downgrade(&app);
        dialogs::prompt_name(
            &app.window,
            i18n::tr("compress_title"),
            i18n::tr("compress_body"),
            &initial,
            i18n::tr("compress_action"),
            true,
            move |mut name| {
                let Some(app) = weak_app.upgrade() else { return };
                if !name.to_lowercase().ends_with(".zip") {
                    name.push_str(".zip");
                }
                if name.contains('/') {
                    app.toast(i18n::tr("name_exists"));
                    return;
                }
                let dest = dir.join(&name);
                if path_lexists(&dest) {
                    app.toast(i18n::tr("name_exists"));
                    return;
                }
                run_app_job_tracked(
                    &app,
                    i18n::tr("compress_title"),
                    Job::CompressZip {
                        sources,
                        dest: dest.clone(),
                    },
                    Some(dest.clone()),
                    Some(crate::undo::Plan::Create(dest)),
                    |_| {},
                );
            },
        );
    }

    /// Extract every selected archive into a new folder beside it.
    pub fn extract_selected(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let Some(dir) = self.current_dir() else { return };
        let Some(app) = self.app.upgrade() else { return };
        let archives: Vec<(PathBuf, crate::archive::ArchiveKind)> = self
            .selected()
            .into_iter()
            .filter(|d| !d.is_dir)
            .filter_map(|d| crate::archive::kind_of(&d.name).map(|k| (d.path.clone(), k)))
            .collect();
        if archives.is_empty() {
            return;
        }
        // Plan destination folders first so two archives never share one.
        let mut planned = Vec::new();
        let mut reserved: Vec<PathBuf> = Vec::new();
        for (archive, kind) in archives {
            let name = archive
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let base = crate::archive::extract_folder_name(&name);
            let mut dest = dir.join(&base);
            if path_lexists(&dest) || reserved.contains(&dest) {
                let mut i = 2;
                loop {
                    let candidate = dir.join(format!("{base} {i}"));
                    if !path_lexists(&candidate) && !reserved.contains(&candidate) {
                        dest = candidate;
                        break;
                    }
                    i += 1;
                }
            }
            reserved.push(dest.clone());
            planned.push((archive, dest, kind));
        }
        self.run_extract_queue(&app, planned);
    }

    fn run_extract_queue(
        self: &Rc<Self>,
        app: &Rc<AppState>,
        planned: Vec<(PathBuf, PathBuf, crate::archive::ArchiveKind)>,
    ) {
        let planned = Rc::new(RefCell::new(planned));
        self.run_extract_shared(app, planned);
    }

    fn run_extract_shared(
        self: &Rc<Self>,
        app: &Rc<AppState>,
        planned: Rc<RefCell<Vec<(PathBuf, PathBuf, crate::archive::ArchiveKind)>>>,
    ) {
        if planned.borrow().is_empty() {
            return;
        }
        let (archive, dest, kind) = planned.borrow_mut().remove(0);
        let weak_browser = Rc::downgrade(self);
        let weak_app = Rc::downgrade(app);
        let planned_next = planned.clone();
        run_app_job_tracked(
            app,
            i18n::tr("extract_here"),
            Job::Extract {
                archive,
                dest: dest.clone(),
                kind,
            },
            Some(dest.clone()),
            Some(crate::undo::Plan::Create(dest)),
            move |_| {
                let (Some(browser), Some(app)) = (weak_browser.upgrade(), weak_app.upgrade()) else {
                    return;
                };
                browser.run_extract_shared(&app, planned_next.clone());
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Rename / new folder / new file
// ---------------------------------------------------------------------------

impl Browser {
    pub fn rename_selected(self: &Rc<Self>) {
        if self.is_trash() {
            return;
        }
        let sel = self.selected();
        if sel.len() != 1 {
            return;
        }
        let d = &sel[0];
        let Some(app) = self.app.upgrade() else { return };
        let weak_app = Rc::downgrade(&app);
        let old_path = d.path.clone();
        let old_name = d.name.clone();
        let old_name_for_cb = old_name.clone();
        dialogs::prompt_name(
            &app.window,
            i18n::tr("rename_title"),
            i18n::tr("rename_body"),
            &old_name,
            i18n::tr("rename_action"),
            true,
            move |new_name| {
                if new_name == old_name_for_cb {
                    return;
                }
                let Some(app) = weak_app.upgrade() else { return };
                let Some(parent) = old_path.parent() else { return };
                let target = parent.join(&new_name);
                if path_lexists(&target) {
                    app.toast(i18n::tr("name_exists"));
                    return;
                }
                match std::fs::rename(&old_path, &target) {
                    Ok(()) => {
                        app.record_undo(crate::undo::UndoEntry::Moved {
                            pairs: vec![(target.clone(), old_path.clone())],
                        });
                        app.after_fs_change(Some(target));
                    }
                    Err(e) => {
                        dialogs::error(&app.window, i18n::tr("rename_failed"), &e.to_string());
                    }
                }
            },
        );
    }

    pub fn new_folder(self: &Rc<Self>) {
        self.new_entry(true);
    }

    pub fn new_file(self: &Rc<Self>) {
        self.new_entry(false);
    }

    fn new_entry(self: &Rc<Self>, folder: bool) {
        if self.is_trash() {
            return;
        }
        let Some(app) = self.app.upgrade() else { return };
        let Some(dir) = self.current_dir() else { return };
        let base = if folder {
            i18n::tr("new_folder_default")
        } else {
            i18n::tr("new_file_default")
        };
        let initial = unique_new_name(&dir, base, folder);
        let heading = if folder {
            i18n::tr("new_folder_title")
        } else {
            i18n::tr("new_file_title")
        };
        let body = if folder {
            i18n::tr("new_folder_body")
        } else {
            i18n::tr("new_file_body")
        };
        let weak_app = Rc::downgrade(&app);
        dialogs::prompt_name(
            &app.window,
            heading,
            body,
            &initial,
            i18n::tr("create"),
            true,
            move |name| {
                let Some(app) = weak_app.upgrade() else { return };
                let target = dir.join(&name);
                if path_lexists(&target) {
                    app.toast(i18n::tr("name_exists"));
                    return;
                }
                let res = if folder {
                    std::fs::create_dir(&target)
                } else {
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&target)
                        .map(|_| ())
                };
                match res {
                    Ok(()) => {
                        app.record_undo(crate::undo::UndoEntry::Created {
                            paths: vec![target.clone()],
                        });
                        app.after_fs_change(Some(target));
                    }
                    Err(e) => {
                        dialogs::error(&app.window, i18n::tr("operation_failed"), &e.to_string());
                    }
                }
            },
        );
    }
}




/// When moving through history from `from` into `target`, pick the first
/// folder on the path towards the place we came from so that it is selected
/// in the listing (like Dolphin's "reveal current folder" behaviour).
fn reveal_target(target: &Location, from: &Location) -> Option<PathBuf> {
    let (Location::Local(t), Location::Local(f)) = (target, from) else {
        return None;
    };
    let rel = f.strip_prefix(t).ok()?;
    let first = rel.components().next()?;
    if let Component::Normal(part) = first {
        Some(t.join(part))
    } else {
        None
    }
}
