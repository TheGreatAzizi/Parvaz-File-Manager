// SPDX-License-Identifier: GPL-3.0-or-later
//! Embedded terminal panel (F4), like Dolphin's terminal panel.
//!
//! A shell runs on a pseudo-terminal created with forkpty. Output is parsed by
//! a small VT100-style screen and drawn in a monospace label; key presses are
//! translated back into terminal input. Colours and text attributes are
//! ignored. The external terminal launcher stays available in the menu.

use crate::i18n;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;

// ---------------------------------------------------------------- screen ---

#[derive(Clone)]
struct Screen {
    cols: usize,
    rows: usize,
    grid: Vec<Vec<char>>,
    cx: usize,
    cy: usize,
    scrollback: Vec<String>,
    pending: Vec<u8>,
    saved: (usize, usize),
}

const SCROLLBACK_MAX: usize = 2000;

impl Screen {
    fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            grid: vec![vec![' '; cols]; rows],
            cx: 0,
            cy: 0,
            scrollback: Vec::new(),
            pending: Vec::new(),
            saved: (0, 0),
        }
    }

    fn push_scrollback(&mut self, line: &[char]) {
        let s: String = line.iter().collect::<String>().trim_end().to_string();
        self.scrollback.push(s);
        if self.scrollback.len() > SCROLLBACK_MAX {
            self.scrollback.remove(0);
        }
    }

    fn line_feed(&mut self) {
        if self.cy + 1 >= self.rows {
            let line = self.grid.remove(0);
            self.push_scrollback(&line);
            self.grid.push(vec![' '; self.cols]);
        } else {
            self.cy += 1;
        }
    }

    fn put(&mut self, c: char) {
        if self.cx >= self.cols {
            self.cx = 0;
            self.line_feed();
        }
        self.grid[self.cy][self.cx] = c;
        self.cx += 1;
    }

    fn feed(&mut self, bytes: &[u8]) {
        let mut data = std::mem::take(&mut self.pending);
        data.extend_from_slice(bytes);
        let mut i = 0;
        while i < data.len() {
            let b = data[i];
            if b == 0x1b {
                match self.escape(&data[i..]) {
                    Some(n) => i += n,
                    None => {
                        self.pending = data[i..].to_vec();
                        return;
                    }
                }
                continue;
            }
            if b < 0x80 {
                self.control_or_char(b);
                i += 1;
                continue;
            }
            let len = if b >= 0xf0 {
                4
            } else if b >= 0xe0 {
                3
            } else if b >= 0xc0 {
                2
            } else {
                1
            };
            if i + len > data.len() {
                self.pending = data[i..].to_vec();
                return;
            }
            match std::str::from_utf8(&data[i..i + len]) {
                Ok(s) => {
                    for c in s.chars() {
                        self.put(c);
                    }
                }
                Err(_) => self.put('\u{fffd}'),
            }
            i += len;
        }
    }

    fn control_or_char(&mut self, b: u8) {
        match b {
            b'\r' => self.cx = 0,
            b'\n' | 0x0b | 0x0c => self.line_feed(),
            0x08 => self.cx = self.cx.saturating_sub(1),
            b'\t' => {
                let next = ((self.cx / 8) + 1) * 8;
                self.cx = next.min(self.cols - 1);
            }
            c if c < 0x20 || c == 0x7f => {}
            c => self.put(c as char),
        }
    }

    fn escape(&mut self, s: &[u8]) -> Option<usize> {
        if s.len() < 2 {
            return None;
        }
        match s[1] {
            b'[' => {
                let mut j = 2;
                while j < s.len() && !(0x40..=0x7e).contains(&s[j]) {
                    j += 1;
                }
                if j >= s.len() {
                    return None;
                }
                let params = String::from_utf8_lossy(&s[2..j]).to_string();
                self.csi(&params, s[j]);
                Some(j + 1)
            }
            b']' => {
                let mut j = 2;
                while j < s.len() {
                    if s[j] == 0x07 {
                        return Some(j + 1);
                    }
                    if s[j] == 0x1b && j + 1 < s.len() && s[j + 1] == b'\\' {
                        return Some(j + 2);
                    }
                    j += 1;
                }
                None
            }
            b'(' | b')' | b'*' | b'+' | b'#' => {
                if s.len() < 3 {
                    None
                } else {
                    Some(3)
                }
            }
            b'7' => {
                self.saved = (self.cx, self.cy);
                Some(2)
            }
            b'8' => {
                self.cx = self.saved.0.min(self.cols - 1);
                self.cy = self.saved.1.min(self.rows - 1);
                Some(2)
            }
            b'M' => {
                if self.cy == 0 {
                    self.grid.pop();
                    self.grid.insert(0, vec![' '; self.cols]);
                } else {
                    self.cy -= 1;
                }
                Some(2)
            }
            b'c' => {
                *self = Screen::new(self.cols, self.rows);
                Some(2)
            }
            _ => Some(2),
        }
    }

    fn csi(&mut self, params: &str, fin: u8) {
        let private = params.starts_with('?');
        let nums: Vec<usize> = params
            .trim_start_matches(['?', '>', '!'])
            .split(';')
            .map(|p| p.trim().parse::<usize>().unwrap_or(0))
            .collect();
        let n = |i: usize, default: usize| -> usize {
            match nums.get(i) {
                Some(0) | None => default,
                Some(v) => *v,
            }
        };
        match fin {
            b'A' => self.cy = self.cy.saturating_sub(n(0, 1)),
            b'B' => self.cy = (self.cy + n(0, 1)).min(self.rows - 1),
            b'C' => self.cx = (self.cx + n(0, 1)).min(self.cols - 1),
            b'D' => self.cx = self.cx.saturating_sub(n(0, 1)),
            b'E' => {
                self.cy = (self.cy + n(0, 1)).min(self.rows - 1);
                self.cx = 0;
            }
            b'F' => {
                self.cy = self.cy.saturating_sub(n(0, 1));
                self.cx = 0;
            }
            b'G' => self.cx = (n(0, 1) - 1).min(self.cols - 1),
            b'd' => self.cy = (n(0, 1) - 1).min(self.rows - 1),
            b'H' | b'f' => {
                self.cy = (n(0, 1) - 1).min(self.rows - 1);
                self.cx = (n(1, 1) - 1).min(self.cols - 1);
            }
            b'J' => {
                let mode = nums.first().copied().unwrap_or(0);
                match mode {
                    0 => {
                        for x in self.cx..self.cols {
                            self.grid[self.cy][x] = ' ';
                        }
                        for y in self.cy + 1..self.rows {
                            self.grid[y] = vec![' '; self.cols];
                        }
                    }
                    1 => {
                        for y in 0..self.cy {
                            self.grid[y] = vec![' '; self.cols];
                        }
                        for x in 0..=self.cx.min(self.cols - 1) {
                            self.grid[self.cy][x] = ' ';
                        }
                    }
                    _ => {
                        for y in 0..self.rows {
                            self.grid[y] = vec![' '; self.cols];
                        }
                    }
                }
            }
            b'K' => {
                let mode = nums.first().copied().unwrap_or(0);
                match mode {
                    0 => {
                        for x in self.cx..self.cols {
                            self.grid[self.cy][x] = ' ';
                        }
                    }
                    1 => {
                        for x in 0..=self.cx.min(self.cols - 1) {
                            self.grid[self.cy][x] = ' ';
                        }
                    }
                    _ => self.grid[self.cy] = vec![' '; self.cols],
                }
            }
            b'P' => {
                let count = n(0, 1);
                let row = &mut self.grid[self.cy];
                for _ in 0..count {
                    if self.cx < row.len() {
                        row.remove(self.cx);
                        row.push(' ');
                    }
                }
            }
            b'@' => {
                let count = n(0, 1);
                let row = &mut self.grid[self.cy];
                for _ in 0..count {
                    row.insert(self.cx.min(row.len()), ' ');
                    row.truncate(self.cols);
                }
            }
            b'X' => {
                let count = n(0, 1);
                for x in self.cx..(self.cx + count).min(self.cols) {
                    self.grid[self.cy][x] = ' ';
                }
            }
            b's' => self.saved = (self.cx, self.cy),
            b'u' => {
                self.cx = self.saved.0.min(self.cols - 1);
                self.cy = self.saved.1.min(self.rows - 1);
            }
            b'h' | b'l' if private && nums.contains(&1049) => {
                for y in 0..self.rows {
                    self.grid[y] = vec![' '; self.cols];
                }
                self.cx = 0;
                self.cy = 0;
            }
            _ => {}
        }
    }

    fn render(&self) -> String {
        let mut out = String::new();
        let start = self.scrollback.len().saturating_sub(400);
        for line in &self.scrollback[start..] {
            out.push_str(line);
            out.push('\n');
        }
        for (y, line) in self.grid.iter().enumerate() {
            let mut s: String = line.iter().collect();
            if y == self.cy {
                let mut chars: Vec<char> = line.clone();
                let at = self.cx.min(self.cols - 1);
                if chars[at] == ' ' {
                    chars[at] = '_';
                }
                s = chars.into_iter().collect();
            }
            out.push_str(s.trim_end_matches(' '));
            if y + 1 < self.grid.len() {
                out.push('\n');
            }
        }
        out
    }
}

// ------------------------------------------------------------------- pty ---

struct Pty {
    fd: i32,
    pid: libc::pid_t,
}

fn spawn_shell(dir: &Path, cols: usize, rows: usize) -> Result<Pty, String> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty() && Path::new(s).exists())
        .unwrap_or_else(|| "/bin/bash".to_string());
    let c_shell = CString::new(shell).map_err(|e| e.to_string())?;
    let c_dir = CString::new(dir.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut master: libc::c_int = -1;
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    ws.ws_col = cols as u16;
    ws.ws_row = rows as u16;
    let pid = unsafe { libc::forkpty(&mut master, std::ptr::null_mut(), std::ptr::null_mut(), &mut ws) };
    if pid < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if pid == 0 {
        unsafe {
            libc::chdir(c_dir.as_ptr());
            libc::setenv(c"TERM".as_ptr(), c"xterm".as_ptr(), 1);
            libc::execl(c_shell.as_ptr(), c_shell.as_ptr(), std::ptr::null::<libc::c_char>());
            libc::_exit(127);
        }
    }
    unsafe {
        let flags = libc::fcntl(master, libc::F_GETFL);
        libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    Ok(Pty { fd: master, pid })
}

// ----------------------------------------------------------------- panel ---

pub struct TerminalPanel {
    pub widget: gtk::Box,
    label: gtk::Label,
    scroll: gtk::ScrolledWindow,
    title: gtk::Label,
    screen: RefCell<Screen>,
    pty: RefCell<Option<Pty>>,
}

impl TerminalPanel {
    pub fn new() -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.add_css_class("parvaz-terminal-panel");
        widget.set_visible(false);

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bar.add_css_class("parvaz-terminal-bar");
        let title = gtk::Label::new(Some(i18n::tr("embedded_terminal")));
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        title.add_css_class("parvaz-terminal-title");
        bar.append(&title);
        widget.append(&bar);

        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_yalign(1.0);
        label.set_focusable(true);
        label.set_selectable(true);
        label.set_hexpand(true);
        label.set_vexpand(true);
        label.add_css_class("parvaz-terminal");
        label.set_direction(gtk::TextDirection::Ltr);
        // Handle keys on the terminal itself, before window-level shortcuts
        // and type-ahead see them.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        label.add_controller(keys.clone());
        let click = gtk::GestureClick::new();
        {
            let label = label.clone();
            click.connect_pressed(move |_, _, _, _| {
                label.grab_focus();
            });
        }
        label.add_controller(click);

        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        scroll.set_child(Some(&label));
        scroll.set_min_content_height(190);
        scroll.set_direction(gtk::TextDirection::Ltr);
        widget.append(&scroll);

        let panel = Rc::new(Self {
            widget,
            label,
            scroll,
            title,
            screen: RefCell::new(Screen::new(100, 12)),
            pty: RefCell::new(None),
        });
        {
            let weak = Rc::downgrade(&panel);
            keys.connect_key_pressed(move |_, key, _, state| {
                let Some(panel) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                if key == gtk::gdk::Key::F4 {
                    panel.hide();
                    return glib::Propagation::Stop;
                }
                if panel.handle_key(key, state) {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        panel
    }

    pub fn is_visible(&self) -> bool {
        self.widget.is_visible()
    }

    pub fn focus_is_inside(&self, focus: Option<&gtk::Widget>) -> bool {
        let Some(f) = focus else { return false };
        self.is_visible() && (f == self.label.upcast_ref::<gtk::Widget>() || f.is_ancestor(&self.widget))
    }

    pub fn show(self: &Rc<Self>, dir: &Path) {
        self.widget.set_visible(true);
        if self.pty.borrow().is_none() {
            self.start(dir);
        }
        self.label.grab_focus();
    }

    pub fn hide(&self) {
        self.widget.set_visible(false);
    }

    /// True when typed keys should be delivered to the shell. Only when the
    /// terminal itself actually owns keyboard focus; once the user clicks the
    /// file list or another widget, keys must go there instead.
    pub fn wants_keys(&self, focus: Option<&gtk::Widget>) -> bool {
        self.is_visible() && self.focus_is_inside(focus)
    }

    fn start(self: &Rc<Self>, dir: &Path) {
        *self.screen.borrow_mut() = Screen::new(100, 12);
        match spawn_shell(dir, 100, 12) {
            Ok(pty) => {
                let fd = pty.fd;
                *self.pty.borrow_mut() = Some(pty);
                self.title
                    .set_text(&format!("{} — {}", i18n::tr("embedded_terminal"), crate::model::display_path(dir)));
                let _ = fd;
                let weak = Rc::downgrade(self);
                glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
                    let Some(panel) = weak.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    if panel.read_ready() {
                        glib::ControlFlow::Continue
                    } else {
                        glib::ControlFlow::Break
                    }
                });
            }
            Err(e) => {
                self.label.set_text(&format!("{}: {e}", i18n::tr("error")));
            }
        }
    }

    fn read_ready(&self) -> bool {
        let Some(fd) = self.pty.borrow().as_ref().map(|p| p.fd) else {
            return false;
        };
        let mut buf = [0u8; 8192];
        let mut alive = true;
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n > 0 {
                self.screen.borrow_mut().feed(&buf[..n as usize]);
                if (n as usize) < buf.len() {
                    break;
                }
            } else if n == 0 {
                alive = false;
                break;
            } else {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::WouldBlock {
                    break;
                }
                if err.raw_os_error() == Some(libc::EIO) {
                    alive = false;
                }
                break;
            }
        }
        self.redraw();
        if !alive {
            if let Some(p) = self.pty.borrow_mut().take() {
                unsafe {
                    libc::close(p.fd);
                    libc::waitpid(p.pid, std::ptr::null_mut(), libc::WNOHANG);
                }
            }
            self.title.set_text(&format!(
                "{} — {}",
                i18n::tr("embedded_terminal"),
                i18n::tr("terminal_exited")
            ));
            return false;
        }
        true
    }

    fn redraw(&self) {
        let text = self.screen.borrow().render();
        self.label.set_text(&text);
        let adj = self.scroll.vadjustment();
        glib::idle_add_local_once(move || {
            adj.set_value(adj.upper() - adj.page_size());
        });
    }

    /// Send the shell a cd to dir.
    pub fn cd(&self, dir: &Path) {
        if self.pty.borrow().is_none() {
            return;
        }
        let quoted = format!("'{}'", dir.to_string_lossy().replace('\'', "'\\''"));
        let mut bytes = vec![0x15];
        bytes.extend_from_slice(format!(" cd {quoted}\n").as_bytes());
        self.write(&bytes);
        self.title
            .set_text(&format!("{} — {}", i18n::tr("embedded_terminal"), crate::model::display_path(dir)));
    }

    fn write(&self, bytes: &[u8]) {
        if let Some(p) = self.pty.borrow().as_ref() {
            unsafe {
                libc::write(p.fd, bytes.as_ptr() as *const libc::c_void, bytes.len());
            }
        }
    }

    /// Copy the currently selected text in the terminal to the clipboard.
    fn copy_selection(&self) {
        let Some((start, end)) = self.label.selection_bounds() else {
            return;
        };
        let text = self.label.text();
        let start = start.max(0) as usize;
        let end = end.max(0) as usize;
        if end <= start {
            return;
        }
        let selected: String = text.chars().skip(start).take(end - start).collect();
        if selected.is_empty() {
            return;
        }
        if let Some(display) = gtk::gdk::Display::default() {
            display.clipboard().set_text(&selected);
        }
    }

    /// Paste clipboard text into the running shell.
    fn paste_clipboard(self: &Rc<Self>) {
        let Some(display) = gtk::gdk::Display::default() else {
            return;
        };
        let weak = Rc::downgrade(self);
        display
            .clipboard()
            .read_text_async(None::<&gio::Cancellable>, move |res| {
                let Ok(Some(text)) = res else { return };
                let Some(panel) = weak.upgrade() else {
                    return;
                };
                if panel.pty.borrow().is_none() {
                    return;
                }
                panel.write(text.as_bytes());
            });
    }

    /// Handle a key press while the terminal has focus. Returns true when
    /// the key was consumed.
    pub fn handle_key(self: &Rc<Self>, key: gtk::gdk::Key, state: gtk::gdk::ModifierType) -> bool {
        use gtk::gdk::Key;
        let ctrl = state.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        let alt = state.contains(gtk::gdk::ModifierType::ALT_MASK);
        let shift = state.contains(gtk::gdk::ModifierType::SHIFT_MASK);
        if ctrl && shift {
            let ch = key.to_unicode().map(|c| c.to_ascii_lowercase());
            if matches!(key, Key::c | Key::C) || ch == Some('c') {
                self.copy_selection();
                return true;
            }
            if matches!(key, Key::v | Key::V) || ch == Some('v') {
                self.paste_clipboard();
                return true;
            }
            // Leave other Ctrl+Shift chords to the window shortcuts.
            return false;
        }
        let seq: Option<Vec<u8>> = match key {
            Key::Return | Key::KP_Enter => Some(b"\r".to_vec()),
            Key::BackSpace => Some(vec![0x7f]),
            Key::Tab | Key::ISO_Left_Tab => Some(b"\t".to_vec()),
            Key::Escape => Some(vec![0x1b]),
            Key::Up | Key::KP_Up => Some(b"\x1b[A".to_vec()),
            Key::Down | Key::KP_Down => Some(b"\x1b[B".to_vec()),
            Key::Right | Key::KP_Right => Some(b"\x1b[C".to_vec()),
            Key::Left | Key::KP_Left => Some(b"\x1b[D".to_vec()),
            Key::Home | Key::KP_Home => Some(b"\x1b[H".to_vec()),
            Key::End | Key::KP_End => Some(b"\x1b[F".to_vec()),
            Key::Delete | Key::KP_Delete => Some(b"\x1b[3~".to_vec()),
            Key::Page_Up => Some(b"\x1b[5~".to_vec()),
            Key::Page_Down => Some(b"\x1b[6~".to_vec()),
            _ => None,
        };
        if let Some(s) = seq {
            self.write(&s);
            return true;
        }
        if ctrl {
            if let Some(ch) = key.to_unicode() {
                let c = ch.to_ascii_lowercase();
                if c.is_ascii_alphabetic() {
                    let code = (c as u8) - b'a' + 1;
                    self.write(&[code]);
                    return true;
                }
            }
            return false;
        }
        if let Some(ch) = key.to_unicode() {
            if !ch.is_control() {
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                let mut bytes = Vec::new();
                if alt {
                    bytes.push(0x1b);
                }
                bytes.extend_from_slice(s.as_bytes());
                self.write(&bytes);
                return true;
            }
        }
        false
    }
}

impl Drop for TerminalPanel {
    fn drop(&mut self) {
        if let Some(p) = self.pty.borrow_mut().take() {
            unsafe {
                libc::kill(p.pid, libc::SIGHUP);
                libc::close(p.fd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_and_newlines() {
        let mut s = Screen::new(20, 4);
        s.feed(b"hello\r\nworld");
        let r = s.render();
        assert!(r.contains("hello"));
        assert!(r.contains("world"));
        assert_eq!(s.cy, 1);
        assert_eq!(s.cx, 5);
    }

    #[test]
    fn utf8_persian_split_across_reads() {
        let mut s = Screen::new(20, 4);
        let bytes = "سلام".as_bytes();
        s.feed(&bytes[..3]);
        s.feed(&bytes[3..]);
        assert!(s.render().contains("سلام"));
    }

    #[test]
    fn cursor_movement_and_erase() {
        let mut s = Screen::new(20, 4);
        s.feed(b"abcdef\x1b[3DXY\x1b[K");
        let line: String = s.grid[0].iter().collect();
        assert_eq!(line.trim_end(), "abcXY");
        s.feed(b"\x1b[2;1Hsecond\x1b[1;1H\x1b[2K");
        let first: String = s.grid[0].iter().collect();
        assert_eq!(first.trim_end(), "");
        let second: String = s.grid[1].iter().collect();
        assert_eq!(second.trim_end(), "second");
    }

    #[test]
    fn colours_and_titles_are_ignored_and_scrollback_works() {
        let mut s = Screen::new(20, 3);
        s.feed(b"\x1b]0;title\x07\x1b[1;32mgreen\x1b[0m\r\n");
        for i in 0..5 {
            s.feed(format!("line{i}\r\n").as_bytes());
        }
        let r = s.render();
        assert!(r.contains("green"));
        assert!(!r.contains("title"));
        assert!(r.contains("line4"));
        assert!(!s.scrollback.is_empty());
    }

    #[test]
    fn backspace_and_carriage_return() {
        let mut s = Screen::new(20, 3);
        s.feed(b"abc\x08 \x08");
        let line: String = s.grid[0].iter().collect();
        assert_eq!(line.trim_end(), "ab");
        s.feed(b"\rZ");
        let line: String = s.grid[0].iter().collect();
        assert_eq!(line.trim_end(), "Zb");
    }
}
