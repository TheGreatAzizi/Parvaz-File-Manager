// SPDX-License-Identifier: GPL-3.0-or-later
//! Column view: a horizontal sequence of linked listing columns, in the
//! style of the macOS Finder.
//!
//! Column 0 shows the contents of the current location. Selecting a folder
//! in column N opens column N+1 with that folder's contents (and tells the
//! owning Browser, so breadcrumbs / title / history follow the deepest
//! selection). Selecting a file closes every column after it. Each column
//! loads on a worker thread; results are dropped when a column is closed or
//! superseded, and a column re-selects the path it showed before a reload.

use crate::browser::Browser;
use crate::i18n;
use crate::model::{self, FileData, SortState};
use gtk::gdk;
use gtk::gio;
use gtk::glib::{self, BoxedAnyObject};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// One listing column: its directory, model chain (store -> sorter ->
/// selection), widgets, and the path it should re-select after a reload.
struct Column {
    dir: PathBuf,
    store: gio::ListStore,
    sorter: gtk::CustomSorter,
    selection: gtk::MultiSelection,
    view: gtk::ListView,
    scroll: gtk::ScrolledWindow,
    selected_path: RefCell<Option<PathBuf>>,
    gen: Cell<u64>,
}

pub struct ColumnView {
    /// The horizontal scroller holding every column.
    pub widget: gtk::ScrolledWindow,
    inner: gtk::Box,
    columns: RefCell<Vec<Rc<Column>>>,
    weak: Weak<Browser>,
    show_hidden: Cell<bool>,
    sort_cell: Rc<Cell<SortState>>,
    prefix: RefCell<String>,
    prefix_time: Cell<Instant>,
    /// Set while re-selecting paths after a reload, so the selection
    /// machinery does not treat programmatic changes as user navigation.
    suppress: Cell<bool>,
    placeholder: RefCell<Option<gtk::Label>>,
}

impl ColumnView {
    pub fn new(weak: &Weak<Browser>, show_hidden: bool, sort: SortState) -> Rc<Self> {
        let widget = gtk::ScrolledWindow::new();
        widget.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        widget.set_hexpand(true);
        widget.set_vexpand(true);
        widget.add_css_class("parvaz-columns-scroll");

        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        inner.set_hexpand(true);
        inner.set_vexpand(true);
        widget.set_child(Some(&inner));

        Rc::new(Self {
            widget,
            inner,
            columns: RefCell::new(Vec::new()),
            weak: weak.clone(),
            show_hidden: Cell::new(show_hidden),
            sort_cell: Rc::new(Cell::new(sort)),
            prefix: RefCell::new(String::new()),
            prefix_time: Cell::new(Instant::now()),
            suppress: Cell::new(false),
            placeholder: RefCell::new(None),
        })
    }

    /// Reset the view to show the contents of `dir` (or the placeholder when
    /// `dir` is None, e.g. the Trash).
    pub fn set_root(self: &Rc<Self>, dir: Option<&Path>) {
        let cols: Vec<Rc<Column>> = self.columns.borrow_mut().drain(..).collect();
        for col in &cols {
            self.inner.remove(&col.scroll);
        }
        self.prefix.borrow_mut().clear();
        self.clear_placeholder();
        match dir {
            Some(dir) => self.new_column(dir),
            None => self.show_placeholder(),
        }
    }

    /// Re-read every open column, keeping their selections.
    pub fn reload(self: &Rc<Self>) {
        let cols: Vec<Rc<Column>> = self.columns.borrow().clone();
        for col in cols {
            self.spawn_load(&col);
        }
    }

    pub fn set_show_hidden(&self, on: bool) {
        self.show_hidden.set(on);
    }

    pub fn set_sort(self: &Rc<Self>, sort: SortState) {
        self.sort_cell.set(sort);
        for col in self.columns.borrow().iter() {
            col.sorter.changed(gtk::SorterChange::Different);
        }
    }

    /// The items selected in the deepest column that has a selection.
    pub fn selected(&self) -> Vec<FileData> {
        let cols = self.columns.borrow();
        for col in cols.iter().rev() {
            let bitset = col.selection.selection();
            let mut out = Vec::new();
            if let Some((mut iter, first)) = gtk::BitsetIter::init_first(&bitset) {
                if let Some(obj) = col.selection.item(first) {
                    if let Some(d) = model::unpack(&obj) {
                        out.push(d);
                    }
                }
                while let Some(pos) = iter.next() {
                    if let Some(obj) = col.selection.item(pos) {
                        if let Some(d) = model::unpack(&obj) {
                            out.push(d);
                        }
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        Vec::new()
    }

    /// Number of rows in the deepest column.
    pub fn visible_count(&self) -> usize {
        self.columns
            .borrow()
            .last()
            .map(|c| c.store.n_items() as usize)
            .unwrap_or(0)
    }

    pub fn select_all(&self) {
        if let Some(col) = self.columns.borrow().last() {
            let _ = col.selection.select_all();
        }
    }

    fn active_column(&self) -> Option<(gtk::MultiSelection,)> {
        let cols = self.columns.borrow();
        for col in cols.iter().rev() {
            if col.selection.selection().size() > 0 {
                return Some((col.selection.clone(),));
            }
        }
        cols.last().map(|c| (c.selection.clone(),))
    }

    pub(crate) fn data_at(&self, pos: u32) -> Option<FileData> {
        let (sel,) = self.active_column()?;
        sel.item(pos).and_then(|o| model::unpack(&o))
    }

    pub(crate) fn active_len(&self) -> u32 {
        self.active_column().map(|(sel,)| sel.n_items()).unwrap_or(0)
    }

    pub fn invert_selection(&self) {
        let Some((sel,)) = self.active_column() else { return };
        let n = sel.n_items();
        if n == 0 {
            return;
        }
        let selected = sel.selection();
        let all = gtk::Bitset::new_range(0, n);
        let unselected = all.copy();
        unselected.subtract(&selected);
        sel.set_selection(&unselected, &all);
    }

    pub fn select_positions(&self, positions: &[u32]) {
        let Some((sel,)) = self.active_column() else { return };
        sel.unselect_all();
        for pos in positions {
            sel.select_item(*pos, false);
        }
    }

    /// Type-ahead: accumulate a prefix and jump to the first matching item,
    /// searching from the deepest column upwards.
    pub fn type_ahead(&self, ch: char) {
        let now = Instant::now();
        {
            let mut prefix = self.prefix.borrow_mut();
            if now.duration_since(self.prefix_time.get()) > Duration::from_millis(700) {
                prefix.clear();
            }
            prefix.push(ch);
        }
        self.prefix_time.set(now);
        let p = model::normalize_search(&self.prefix.borrow());
        if p.is_empty() {
            return;
        }
        let target = {
            let cols = self.columns.borrow();
            cols.iter().rev().find_map(|col| {
                let n = col.store.n_items();
                for pos in 0..n {
                    let hit = col
                        .selection
                        .item(pos)
                        .and_then(|obj| model::unpack(&obj))
                        .map(|d| d.name_norm.starts_with(&p))
                        .unwrap_or(false);
                    if hit {
                        return Some((col.clone(), pos));
                    }
                }
                None
            })
        };
        if let Some((col, pos)) = target {
            let _ = col.selection.select_item(pos, true);
            col.view.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
        }
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    fn new_column(self: &Rc<Self>, dir: &Path) {
        let store = gio::ListStore::new::<BoxedAnyObject>();
        let sc = self.sort_cell.clone();
        let sorter = gtk::CustomSorter::new(move |a, b| {
            crate::browser::sort_compare(a, b, sc.get())
        });
        let sorted = gtk::SortListModel::new(Some(store.clone()), Some(sorter.clone()));
        sorted.set_incremental(false);
        let selection = gtk::MultiSelection::new(Some(sorted.clone()));

        // ----- Row factory -----------------------------------------------
        let factory = gtk::SignalListItemFactory::new();
        {
            let weak = self.weak.clone();
            let col_sel = selection.clone();
            factory.connect_setup(move |_, item| {
                let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                row.add_css_class("parvaz-row");
                row.set_hexpand(true);
                attach_column_row_gesture(&row, &weak, &col_sel);
                list_item.set_child(Some(&row));
            });
        }
        {
            let weak = self.weak.clone();
            factory.connect_bind(move |_, item| {
                let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let Some(obj) = list_item.item() else { return };
                let Some(d) = model::unpack(&obj) else { return };
                let Some(row) = list_item
                    .child()
                    .and_then(|c| c.downcast::<gtk::Box>().ok())
                else {
                    return;
                };
                crate::browser::set_row_position(&row, list_item.position());
                let cut = weak
                    .upgrade()
                    .map(|b| b.is_cut_path(&d.path))
                    .unwrap_or(false);
                crate::browser::fill_list_row(&row, &d, false, cut, false);
                // Column view is name-only, like Finder. The shared list row
                // also carries size, type and modified, which squeeze the
                // name down to an ellipsis inside a narrow column.
                hide_column_row_metadata(&row);
            });
        }

        let view = gtk::ListView::new(Some(selection.clone()), Some(factory));
        view.set_show_separators(false);
        // Single click selects (and opens the next column for folders);
        // double click activates, like the Finder.
        view.set_single_click_activate(false);
        view.set_enable_rubberband(false);
        view.add_css_class("parvaz-list");
        view.add_css_class("parvaz-column-view");
        view.set_vexpand(true);

        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_child(Some(&view));
        scroll.set_width_request(220);
        scroll.set_hexpand(false);
        scroll.set_vexpand(true);
        scroll.add_css_class("parvaz-column");

        let col = Rc::new(Column {
            dir: dir.to_path_buf(),
            store: store.clone(),
            sorter,
            selection: selection.clone(),
            view: view.clone(),
            scroll: scroll.clone(),
            selected_path: RefCell::new(None),
            gen: Cell::new(0),
        });

        // Selection changes drive the whole column view.
        {
            let weak_cv = Rc::downgrade(self);
            let weak_browser = self.weak.clone();
            let store_id = store.clone();
            col.selection.connect_selection_changed(move |_, _, _| {
                if let Some(cv) = weak_cv.upgrade() {
                    cv.on_column_selection(&store_id, &weak_browser);
                }
            });
        }
        // Double-click opens the selection through the browser.
        {
            let weak_browser = self.weak.clone();
            view.connect_activate(move |_, _pos| {
                if let Some(b) = weak_browser.upgrade() {
                    b.open_selected(false);
                }
            });
        }

        self.clear_placeholder();
        self.columns.borrow_mut().push(col.clone());
        self.inner.append(&scroll);
        self.spawn_load(&col);
        self.scroll_to_end();
    }

    fn spawn_load(self: &Rc<Self>, col: &Rc<Column>) {
        let gen = col.gen.get().wrapping_add(1);
        col.gen.set(gen);
        let show_hidden = self.show_hidden.get();
        let dir = col.dir.clone();
        let store = col.store.clone();
        let selection = col.selection.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = model::load_directory(&dir, show_hidden);
            let _ = tx.send((gen, res));
        });
        let weak = Rc::downgrade(self);
        let col_weak = Rc::downgrade(col);
        glib::timeout_add_local(Duration::from_millis(15), move || {
            let Some(cv) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Some(col) = col_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok((g, res)) => {
                    if g != col.gen.get() {
                        return glib::ControlFlow::Break;
                    }
                    match res {
                        Ok(items) => {
                            let objs: Vec<BoxedAnyObject> =
                                items.into_iter().map(model::pack).collect();
                            store.remove_all();
                            store.splice(0, 0, &objs);
                            // Re-select the path this column showed before.
                            cv.suppress.set(true);
                            let want = col.selected_path.borrow().clone();
                            if let Some(want) = want {
                                let n = store.n_items();
                                for pos in 0..n {
                                    let hit = selection
                                        .item(pos)
                                        .and_then(|obj| model::unpack(&obj))
                                        .map(|d| d.path == want)
                                        .unwrap_or(false);
                                    if hit {
                                        let _ = selection.select_item(pos, false);
                                        col.view.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
                                        break;
                                    }
                                }
                            }
                            cv.suppress.set(false);
                        }
                        Err(_) => {
                            store.remove_all();
                        }
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    /// Handle a selection change in the column backed by `store_id`.
    fn on_column_selection(
        self: &Rc<Self>,
        store_id: &gio::ListStore,
        weak_browser: &Weak<Browser>,
    ) {
        if self.suppress.get() {
            return;
        }
        let idx = {
            let cols = self.columns.borrow();
            cols.iter().position(|c| &c.store == store_id)
        };
        let Some(idx) = idx else { return };

        // The item selected in this column, if any.
        let item: Option<FileData> = {
            let cols = self.columns.borrow();
            let col = &cols[idx];
            let bitset = col.selection.selection();
            let first_pos = gtk::BitsetIter::init_first(&bitset).map(|(_, first)| first);
            first_pos
                .and_then(|pos| col.selection.item(pos))
                .and_then(|obj| model::unpack(&obj))
        };

        // Close every column after this one.
        {
            let mut cols = self.columns.borrow_mut();
            if cols.len() > idx + 1 {
                for col in cols.drain(idx + 1..) {
                    self.inner.remove(&col.scroll);
                }
            }
        }

        let Some(item) = item else {
            // Nothing selected: just refresh the UI state.
            if let Some(b) = weak_browser.upgrade() {
                b.column_selection_changed();
            }
            return;
        };
        {
            let cols = self.columns.borrow();
            *cols[idx].selected_path.borrow_mut() = Some(item.path.clone());
        }

        if item.is_dir && !item.is_trash {
            self.new_column(&item.path);
            if let Some(b) = weak_browser.upgrade() {
                b.column_folder_selected(item.path.clone());
            }
        }
        if let Some(b) = weak_browser.upgrade() {
            b.column_selection_changed();
        }
    }

    fn scroll_to_end(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(cv) = weak.upgrade() {
                let adj = cv.widget.hadjustment();
                adj.set_value((adj.upper() - adj.page_size()).max(0.0));
            }
        });
    }

    fn show_placeholder(&self) {
        let label = gtk::Label::new(Some(i18n::tr("columns_no_trash")));
        label.set_wrap(true);
        label.set_justify(gtk::Justification::Center);
        label.set_max_width_chars(30);
        label.set_valign(gtk::Align::Center);
        label.set_halign(gtk::Align::Center);
        label.set_hexpand(true);
        label.add_css_class("dim-label");
        self.inner.append(&label);
        *self.placeholder.borrow_mut() = Some(label);
    }

    fn clear_placeholder(&self) {
        if let Some(label) = self.placeholder.borrow_mut().take() {
            self.inner.remove(&label);
        }
    }
}


/// Hide size, type and modified cells on a column-view row so the file name
/// can use the column width. Child order from fill_list_row:
/// [name box, size, middle, modified].
fn hide_column_row_metadata(row: &gtk::Box) {
    let mut idx = 0;
    let mut child = row.first_child();
    while let Some(c) = child {
        if idx >= 1 {
            c.set_visible(false);
        }
        child = c.next_sibling();
        idx += 1;
    }
}

/// Right-click on a column row: select it inside its own column first (so
/// the browser's menus act on the right items), then open the menu.
fn attach_column_row_gesture(
    row: &gtk::Box,
    weak: &Weak<Browser>,
    sel: &gtk::MultiSelection,
) {
    let pos_cell = Rc::new(Cell::new(0u32));
    let pos_for_cb = pos_cell.clone();
    let weak = weak.clone();
    let sel = sel.clone();
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gdk::BUTTON_SECONDARY);
    gesture.connect_pressed(move |gesture, _n, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        let Some(browser) = weak.upgrade() else {
            return;
        };
        let pos = pos_for_cb.get();
        if pos != u32::MAX && !sel.is_selected(pos) {
            let _ = sel.select_item(pos, true);
        }
        browser.present_row_menu(&widget, x, y);
    });
    row.add_controller(gesture);
    unsafe {
        row.set_data("parvaz-row-pos", pos_cell);
    }
}