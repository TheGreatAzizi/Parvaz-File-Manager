// SPDX-License-Identifier: GPL-3.0-or-later
//! Embedded terminal panel stub for platforms without Unix pseudo-terminals.
//!
//! The real panel (src/terminal.rs) uses forkpty. On Windows the panel can be
//! shown but only explains that the embedded terminal is not available there;
//! the external terminal launcher in the menu still works.

use crate::i18n;
use gtk::prelude::*;
use std::path::Path;
use std::rc::Rc;

pub struct TerminalPanel {
    pub widget: gtk::Box,
    label: gtk::Label,
}

impl TerminalPanel {
    pub fn new() -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.add_css_class("parvaz-terminal-panel");
        widget.set_visible(false);
        let label = gtk::Label::new(Some(i18n::tr("embedded_terminal_unsupported")));
        label.set_margin_top(12);
        label.set_margin_bottom(12);
        widget.append(&label);
        Rc::new(Self { widget, label })
    }

    pub fn is_visible(&self) -> bool {
        self.widget.is_visible()
    }

    pub fn focus_is_inside(&self, _focus: Option<&gtk::Widget>) -> bool {
        false
    }

    pub fn show(self: &Rc<Self>, dir: &Path) {
        self.label.set_text(&format!(
            "{} — {}",
            i18n::tr("embedded_terminal_unsupported"),
            dir.display()
        ));
        self.widget.set_visible(true);
    }

    pub fn hide(&self) {
        self.widget.set_visible(false);
    }

    pub fn set_active(&self, _on: bool) {}

    pub fn wants_keys(&self, _focus: Option<&gtk::Widget>) -> bool {
        false
    }

    pub fn cd(&self, dir: &Path) {
        self.label.set_text(&format!(
            "{} — {}",
            i18n::tr("embedded_terminal_unsupported"),
            dir.display()
        ));
    }

    pub fn handle_key(&self, _key: gtk::gdk::Key, _state: gtk::gdk::ModifierType) -> bool {
        false
    }
}
