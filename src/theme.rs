// SPDX-License-Identifier: GPL-3.0-or-later
//! Live theme integration with Noctalia.
//!
//! Noctalia writes the Material You palette generated from the current
//! wallpaper to `~/.config/gtk-4.0/noctalia.css`. Parvaz reads that palette,
//! derives the additional surface / hover / selection tokens its own interface
//! needs, and watches the palette files so the whole window restyles itself as
//! soon as Noctalia picks a new wallpaper or colour scheme — no restart needed.
//!
//! When Noctalia is not installed (no palette file), a built-in Material-style
//! palette is used instead so Parvaz still looks consistent on its own.

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

mod imp {
    pub const APP_CSS: &str = include_str!("../data/style.css");
    pub const PROVIDER_PRIORITY: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;
    pub const RELOAD_DEBOUNCE_MS: u64 = 140;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    /// Follow Noctalia's generated GTK palette live (falls back to the
    /// built-in Material palette when Noctalia has not generated one).
    Noctalia,
    /// Always use the built-in dark Material palette.
    Dark,
    /// Always use the built-in light Material palette.
    Light,
}

impl ThemeMode {
    pub fn from_pref(s: &str) -> Self {
        match s {
            "dark" => Self::Dark,
            "light" => Self::Light,
            _ => Self::Noctalia,
        }
    }

    pub fn pref(self) -> &'static str {
        match self {
            Self::Noctalia => "noctalia",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Theme>>> = const { RefCell::new(None) };
}

/// Switch the running interface palette (called from the settings window).
pub fn set_active_mode(mode: ThemeMode) {
    ACTIVE.with(|slot| {
        if let Some(theme) = slot.borrow().as_ref() {
            theme.set_mode(mode);
        }
    });
}

pub struct Theme {
    provider: gtk::CssProvider,
    css: RefCell<String>,
    dark: Cell<bool>,
    system_dark: Cell<bool>,
    mode: Cell<ThemeMode>,
    scheduled: Rc<Cell<bool>>,
    monitors: RefCell<Vec<gio::FileMonitor>>,
    watched_dirs: RefCell<Vec<PathBuf>>,
    watched_files: RefCell<Vec<PathBuf>>,
}

impl Theme {
    /// Install the live theme provider. Call once after `adw::init()`.
    pub fn install() -> Rc<Self> {
        let system_dark = adw::StyleManager::default().is_dark();
        let mode = ThemeMode::from_pref(&crate::config::Config::stored_theme_mode());
        let (css, dark) = build_css(system_dark, mode);
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&css);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                imp::PROVIDER_PRIORITY,
            );
        }
        apply_color_scheme(dark);

        let theme = Rc::new(Self {
            provider,
            css: RefCell::new(css),
            dark: Cell::new(dark),
            system_dark: Cell::new(system_dark),
            mode: Cell::new(mode),
            scheduled: Rc::new(Cell::new(false)),
            monitors: RefCell::new(Vec::new()),
            watched_dirs: RefCell::new(Vec::new()),
            watched_files: RefCell::new(Vec::new()),
        });
        ACTIVE.with(|slot| *slot.borrow_mut() = Some(theme.clone()));
        theme.ensure_watchers();
        theme
    }

    /// Re-render the palette immediately for a new theme mode.
    pub fn set_mode(&self, mode: ThemeMode) {
        if self.mode.replace(mode) == mode {
            return;
        }
        let (css, dark) = build_css(self.system_dark.get(), mode);
        self.provider.load_from_string(&css);
        *self.css.borrow_mut() = css;
        self.dark.set(dark);
        apply_color_scheme(dark);
    }

    /// Watch the GTK config directories (for file creation/replacement) and
    /// the palette files themselves (for in-place edits and symlink targets).
    fn ensure_watchers(self: &Rc<Self>) {
        let base = glib::user_config_dir();
        self.watch_dir(&base);
        self.watch_dir(&base.join("gtk-4.0"));
        self.watch_dir(&base.join("gtk-3.0"));
        for file in palette_candidates() {
            if let Ok(canon) = fs::canonicalize(&file) {
                if let Some(parent) = canon.parent() {
                    self.watch_dir(parent);
                }
                self.watch_file(&canon);
            }
            // Watch the literal path too, in case it is a symlink that gets
            // rewritten (the target monitor alone would miss the swap).
            self.watch_file(&file);
        }
    }

    fn watch_dir(self: &Rc<Self>, dir: &Path) {
        if !dir.is_dir() || self.watched_dirs.borrow().iter().any(|p| p == dir) {
            return;
        }
        let file = gio::File::for_path(dir);
        let Ok(monitor) = file.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, None::<&gio::Cancellable>)
        else {
            return;
        };
        let weak = Rc::downgrade(self);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(theme) = weak.upgrade() {
                // A newly created directory (e.g. first launch of Noctalia)
                // should be watched from now on as well.
                theme.ensure_watchers();
                theme.schedule_reload();
            }
        });
        self.watched_dirs.borrow_mut().push(dir.to_path_buf());
        self.monitors.borrow_mut().push(monitor);
    }

    fn watch_file(self: &Rc<Self>, file: &Path) {
        if self.watched_files.borrow().iter().any(|p| p == file) {
            return;
        }
        let gfile = gio::File::for_path(file);
        let Ok(monitor) = gfile.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, None::<&gio::Cancellable>) else {
            return;
        };
        let weak = Rc::downgrade(self);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(theme) = weak.upgrade() {
                theme.schedule_reload();
            }
        });
        self.watched_files.borrow_mut().push(file.to_path_buf());
        self.monitors.borrow_mut().push(monitor);
    }

    fn schedule_reload(self: &Rc<Self>) {
        if self.scheduled.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(imp::RELOAD_DEBOUNCE_MS), move || {
            if let Some(theme) = weak.upgrade() {
                theme.scheduled.set(false);
                theme.reload();
            }
        });
    }

    fn reload(&self) {
        let (css, dark) = build_css(self.system_dark.get(), self.mode.get());
        if *self.css.borrow() != css {
            self.provider.load_from_string(&css);
            *self.css.borrow_mut() = css;
        }
        if self.dark.replace(dark) != dark {
            apply_color_scheme(dark);
        }
    }
}

fn apply_color_scheme(dark: bool) {
    adw::StyleManager::default().set_color_scheme(if dark {
        adw::ColorScheme::ForceDark
    } else {
        adw::ColorScheme::ForceLight
    });
}

// ---------------------------------------------------------------------------
// Colour parsing and palette derivation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rgb {
    r: f64,
    g: f64,
    b: f64,
}

impl Rgb {
    fn new(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b }
    }

    fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.trim().trim_start_matches('#');
        let expand = |s: &str| u8::from_str_radix(s, 16).ok();
        match h.len() {
            3 | 4 => {
                let mut it = h.chars();
                let r = expand(&it.next()?.to_string().repeat(2))?;
                let g = expand(&it.next()?.to_string().repeat(2))?;
                let b = expand(&it.next()?.to_string().repeat(2))?;
                Some(Self::new(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
            }
            6 | 8 => {
                let r = expand(&h[0..2])?;
                let g = expand(&h[2..4])?;
                let b = expand(&h[4..6])?;
                Some(Self::new(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
            }
            _ => None,
        }
    }

    fn from_css(value: &str) -> Option<Self> {
        let v = value.trim();
        if v.starts_with('#') {
            return Self::from_hex(v);
        }
        let inner = v
            .strip_prefix("rgba(")
            .or_else(|| v.strip_prefix("rgb("))?
            .strip_suffix(')')?;
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() < 3 {
            return None;
        }
        let parse = |s: &str| -> Option<f64> {
            s.strip_suffix('%')
                .and_then(|p| p.parse::<f64>().ok())
                .map(|p| p / 100.0)
                .or_else(|| s.parse::<f64>().ok().map(|p| p / 255.0))
        };
        Some(Self::new(
            parse(parts[0])?.clamp(0.0, 1.0),
            parse(parts[1])?.clamp(0.0, 1.0),
            parse(parts[2])?.clamp(0.0, 1.0),
        ))
    }

    fn mix(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self::new(
            self.r * (1.0 - t) + other.r * t,
            self.g * (1.0 - t) + other.g * t,
            self.b * (1.0 - t) + other.b * t,
        )
    }

    fn to_hex(self) -> String {
        let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
    }

    fn luminance(self) -> f64 {
        fn linear(c: f64) -> f64 {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Hue in degrees [0, 360), saturation and lightness in [0, 1].
    fn to_hsl(self) -> (f64, f64, f64) {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let l = (max + min) / 2.0;
        if (max - min).abs() < 1e-9 {
            return (0.0, 0.0, l);
        }
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if max == self.r {
            ((self.g - self.b) / d + if self.g < self.b { 6.0 } else { 0.0 }) * 60.0
        } else if max == self.g {
            ((self.b - self.r) / d + 2.0) * 60.0
        } else {
            ((self.r - self.g) / d + 4.0) * 60.0
        };
        (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l)
    }

    fn from_hsl(h: f64, s: f64, l: f64) -> Self {
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let h = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r1, g1, b1) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Self::new(r1 + m, g1 + m, b1 + m)
    }
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    let mut in_comment = false;
    while let Some(c) = chars.next() {
        if in_comment {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_comment = false;
                out.push(' ');
            }
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_comment = true;
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse `@define-color name value;` and `--name: value;` declarations from a
/// GTK palette stylesheet (Noctalia writes both forms).
fn parse_colors(css: &str) -> HashMap<String, Rgb> {
    let cleaned = strip_comments(css);
    let mut map = HashMap::new();
    for stmt in cleaned.split(';') {
        let stmt = stmt.trim();
        if stmt.is_empty() {
            continue;
        }
        if let Some(rest) = stmt.strip_prefix("@define-color") {
            let rest = rest.trim();
            let mut parts = rest.splitn(2, char::is_whitespace);
            if let (Some(name), Some(value)) = (parts.next(), parts.next()) {
                if let Some(rgb) = Rgb::from_css(value.trim()) {
                    map.insert(name.trim().to_string(), rgb);
                }
            }
            continue;
        }
        for line in stmt.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("--") {
                if let Some((name, value)) = rest.split_once(':') {
                    if let Some(rgb) = Rgb::from_css(value.trim()) {
                        map.insert(name.trim().replace('-', "_"), rgb);
                    }
                }
            }
        }
    }
    map
}

fn user_config_dir() -> PathBuf {
    glib::user_config_dir()
}

fn palette_candidates() -> Vec<PathBuf> {
    let cfg = user_config_dir();
    vec![
        cfg.join("gtk-4.0").join("noctalia.css"),
        cfg.join("gtk-3.0").join("noctalia.css"),
    ]
}

fn fallback_css(dark: bool) -> &'static str {
    if dark {
        r#"
        @define-color accent_color #cfbcff;
        @define-color accent_bg_color #cfbcff;
        @define-color accent_fg_color #381e72;
        @define-color destructive_bg_color #f2b8b5;
        @define-color destructive_fg_color #601410;
        @define-color error_bg_color #f2b8b5;
        @define-color error_fg_color #601410;
        @define-color error_color #f2b8b5;
        @define-color window_bg_color #141218;
        @define-color window_fg_color #e6e0e9;
        @define-color view_bg_color #141218;
        @define-color view_fg_color #e6e0e9;
        @define-color headerbar_bg_color #141218;
        @define-color headerbar_fg_color #e6e0e9;
        @define-color popover_bg_color #211f26;
        @define-color popover_fg_color #e6e0e9;
        @define-color card_bg_color #211f26;
        @define-color card_fg_color #e6e0e9;
        @define-color dialog_bg_color #141218;
        @define-color dialog_fg_color #e6e0e9;
        @define-color overview_bg_color #211f26;
        @define-color overview_fg_color #e6e0e9;
        @define-color sidebar_bg_color #211f26;
        @define-color sidebar_fg_color #e6e0e9;
        @define-color secondary_sidebar_bg_color #141218;
        @define-color secondary_sidebar_fg_color #e6e0e9;
        @define-color warning_bg_color #594419;
        @define-color warning_fg_color #ffe1a3;
        @define-color warning_color #f5c46b;
        @define-color success_bg_color #1d4a2a;
        @define-color success_fg_color #b7f1c0;
        @define-color success_color #8fd694;
        "#
    } else {
        r#"
        @define-color accent_color #6750a4;
        @define-color accent_bg_color #6750a4;
        @define-color accent_fg_color #ffffff;
        @define-color destructive_bg_color #b3261e;
        @define-color destructive_fg_color #ffffff;
        @define-color error_bg_color #b3261e;
        @define-color error_fg_color #ffffff;
        @define-color error_color #b3261e;
        @define-color window_bg_color #fdf7ff;
        @define-color window_fg_color #1d1b20;
        @define-color view_bg_color #fdf7ff;
        @define-color view_fg_color #1d1b20;
        @define-color headerbar_bg_color #fdf7ff;
        @define-color headerbar_fg_color #1d1b20;
        @define-color popover_bg_color #f3edf7;
        @define-color popover_fg_color #1d1b20;
        @define-color card_bg_color #f3edf7;
        @define-color card_fg_color #1d1b20;
        @define-color dialog_bg_color #fdf7ff;
        @define-color dialog_fg_color #1d1b20;
        @define-color overview_bg_color #f3edf7;
        @define-color overview_fg_color #1d1b20;
        @define-color sidebar_bg_color #f3edf7;
        @define-color sidebar_fg_color #1d1b20;
        @define-color secondary_sidebar_bg_color #fdf7ff;
        @define-color secondary_sidebar_fg_color #1d1b20;
        @define-color warning_bg_color #ffe1a3;
        @define-color warning_fg_color #3b2a00;
        @define-color warning_color #8a5a00;
        @define-color success_bg_color #c8efd0;
        @define-color success_fg_color #0b3b18;
        @define-color success_color #2e7d32;
        "#
    }
}

fn fallback_is_dark(system_dark: bool) -> bool {
    match std::env::var("GTK_THEME") {
        Ok(theme) if theme.to_ascii_lowercase().contains("dark") => true,
        Ok(theme) if !theme.is_empty() => false,
        _ => system_dark,
    }
}

/// Load palette declarations: prefer Noctalia's generated GTK palette, fall
/// back to the built-in Material-like palette. Returns (colours, dark hint).
fn load_palette_source(system_dark: bool) -> (HashMap<String, Rgb>, Option<bool>) {
    for path in palette_candidates() {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let map = parse_colors(&text);
        if map.contains_key("window_bg_color") && map.contains_key("accent_bg_color") {
            return (map, None);
        }
    }
    let dark = fallback_is_dark(system_dark);
    (parse_colors(fallback_css(dark)), Some(dark))
}

struct Palette {
    dark: bool,
    bg: Rgb,
    view_bg: Rgb,
    fg: Rgb,
    view_fg: Rgb,
    card: Rgb,
    card_fg: Rgb,
    sidebar: Rgb,
    sidebar_fg: Rgb,
    popover: Rgb,
    popover_fg: Rgb,
    headerbar_bg: Rgb,
    headerbar_fg: Rgb,
    accent: Rgb,
    accent_fg: Rgb,
    accent_container: Rgb,
    on_accent_container: Rgb,
    destructive: Rgb,
    destructive_fg: Rgb,
    error: Rgb,
    error_bg: Rgb,
    error_fg: Rgb,
    warning: Rgb,
    warning_bg: Rgb,
    warning_fg: Rgb,
    success: Rgb,
    success_bg: Rgb,
    success_fg: Rgb,
    surface_1: Rgb,
    surface_2: Rgb,
    surface_3: Rgb,
    border: Rgb,
    border_strong: Rgb,
    muted: Rgb,
    muted_2: Rgb,
    hover: Rgb,
    hover_strong: Rgb,
    sel_bg: Rgb,
    sel_bg_hover: Rgb,
    sel_border: Rgb,
    on_sel: Rgb,
    tab_bg: Rgb,
    search_bg: Rgb,
    code_bg: Rgb,
    shadow_alpha: f64,
    shade_alpha: f64,
}

fn pick(map: &HashMap<String, Rgb>, names: &[&str]) -> Option<Rgb> {
    names.iter().find_map(|n| map.get(*n).copied())
}

fn default_dark_color() -> Rgb {
    Rgb::from_hex("#141218").unwrap()
}
fn default_dark_fg() -> Rgb {
    Rgb::from_hex("#e6e0e9").unwrap()
}
fn default_light_color() -> Rgb {
    Rgb::from_hex("#fdf7ff").unwrap()
}
fn default_light_fg() -> Rgb {
    Rgb::from_hex("#1d1b20").unwrap()
}

impl Palette {
    fn from_map(map: &HashMap<String, Rgb>, dark_hint: Option<bool>) -> Self {
        let raw_bg = pick(map, &["window_bg_color", "view_bg_color"]).unwrap_or_else(|| {
            if dark_hint.unwrap_or(true) {
                default_dark_color()
            } else {
                default_light_color()
            }
        });
        let dark = dark_hint.unwrap_or_else(|| raw_bg.luminance() < 0.42);
        let (bg, default_fg) = if dark {
            (raw_bg, default_dark_fg())
        } else {
            (raw_bg, default_light_fg())
        };
        let fg = pick(map, &["window_fg_color", "view_fg_color"]).unwrap_or(default_fg);
        let view_bg = pick(map, &["view_bg_color"]).unwrap_or(bg);
        let view_fg = pick(map, &["view_fg_color"]).unwrap_or(fg);
        let card = pick(map, &["card_bg_color", "popover_bg_color"])
            .unwrap_or_else(|| bg.mix(fg, if dark { 0.055 } else { 0.035 }));
        let card_fg = pick(map, &["card_fg_color"]).unwrap_or(fg);
        let sidebar = pick(map, &["sidebar_bg_color"]).unwrap_or(card);
        let sidebar_fg = pick(map, &["sidebar_fg_color"]).unwrap_or(fg);
        let popover = pick(map, &["popover_bg_color"]).unwrap_or(card);
        let popover_fg = pick(map, &["popover_fg_color"]).unwrap_or(fg);
        let headerbar_bg = pick(map, &["headerbar_bg_color"]).unwrap_or(bg);
        let headerbar_fg = pick(map, &["headerbar_fg_color"]).unwrap_or(fg);

        let accent = pick(map, &["accent_bg_color", "accent_color"]).unwrap_or_else(|| {
            Rgb::from_hex(if dark { "#cfbcff" } else { "#6750a4" }).unwrap()
        });
        let accent_fg = pick(map, &["accent_fg_color"]).unwrap_or_else(|| {
            if accent.luminance() > 0.45 {
                default_dark_fg()
            } else {
                Rgb::from_hex("#ffffff").unwrap()
            }
        });

        // Rich, saturated Material-style container derived from the accent's
        // hue, instead of simply alpha-blending the (often very light) accent
        // into the dark background, which would give a muddy grey selection.
        let (ah, asat, _) = accent.to_hsl();
        let accent_container = if dark {
            Rgb::from_hsl(ah, (asat * 0.60).clamp(0.26, 0.44), 0.32)
        } else {
            Rgb::from_hsl(ah, (asat * 0.62).clamp(0.30, 0.55), 0.89)
        };
        let on_accent_container = if dark {
            Rgb::from_hsl(ah, (asat * 0.55).clamp(0.25, 0.55), 0.93)
        } else {
            Rgb::from_hsl(ah, (asat * 0.65).clamp(0.30, 0.60), 0.20)
        };

        let destructive = pick(map, &["destructive_bg_color", "error_bg_color"]).unwrap_or_else(|| {
            Rgb::from_hex(if dark { "#f2b8b5" } else { "#b3261e" }).unwrap()
        });
        let destructive_fg = pick(map, &["destructive_fg_color", "error_fg_color"]).unwrap_or_else(|| {
            Rgb::from_hex(if dark { "#601410" } else { "#ffffff" }).unwrap()
        });
        let error_bg = pick(map, &["error_bg_color"]).unwrap_or(destructive);
        let error_fg = pick(map, &["error_fg_color"]).unwrap_or(destructive_fg);
        let error = pick(map, &["error_color"]).unwrap_or(error_bg);

        let warning = pick(map, &["warning_color"]).unwrap_or_else(|| {
            Rgb::from_hex(if dark { "#f5c46b" } else { "#8a5a00" }).unwrap()
        });
        let warning_bg = pick(map, &["warning_bg_color"]).unwrap_or_else(|| bg.mix(warning, 0.28));
        let warning_fg = pick(map, &["warning_fg_color"]).unwrap_or(fg);
        let success = pick(map, &["success_color"]).unwrap_or_else(|| {
            Rgb::from_hex(if dark { "#8fd694" } else { "#2e7d32" }).unwrap()
        });
        let success_bg = pick(map, &["success_bg_color"]).unwrap_or_else(|| bg.mix(success, 0.25));
        let success_fg = pick(map, &["success_fg_color"]).unwrap_or(fg);

        let surface_1 = bg.mix(card, 0.55);
        let surface_2 = bg.mix(card, 0.82);
        let surface_3 = card.mix(fg, if dark { 0.075 } else { 0.04 });
        let border = bg.mix(fg, if dark { 0.125 } else { 0.10 });
        let border_strong = bg.mix(fg, if dark { 0.21 } else { 0.17 });
        let muted = fg.mix(bg, if dark { 0.38 } else { 0.42 });
        let muted_2 = fg.mix(bg, if dark { 0.55 } else { 0.58 });
        let hover = surface_1.mix(fg, if dark { 0.075 } else { 0.05 });
        let hover_strong = surface_1.mix(fg, if dark { 0.12 } else { 0.085 });
        let sel_bg = accent_container;
        let sel_bg_hover = sel_bg.mix(accent, if dark { 0.13 } else { 0.09 });
        let sel_border = sel_bg.mix(accent, if dark { 0.34 } else { 0.42 });
        let on_sel = on_accent_container;
        let tab_bg = bg.mix(card, 0.42);
        let search_bg = surface_2;
        let code_bg = if dark {
            card.mix(bg, 0.55)
        } else {
            card.mix(fg, 0.035)
        };

        Self {
            dark,
            bg,
            view_bg,
            fg,
            view_fg,
            card,
            card_fg,
            sidebar,
            sidebar_fg,
            popover,
            popover_fg,
            headerbar_bg,
            headerbar_fg,
            accent,
            accent_fg,
            accent_container,
            on_accent_container,
            destructive,
            destructive_fg,
            error,
            error_bg,
            error_fg,
            warning,
            warning_bg,
            warning_fg,
            success,
            success_bg,
            success_fg,
            surface_1,
            surface_2,
            surface_3,
            border,
            border_strong,
            muted,
            muted_2,
            hover,
            hover_strong,
            sel_bg,
            sel_bg_hover,
            sel_border,
            on_sel,
            tab_bg,
            search_bg,
            code_bg,
            shadow_alpha: if dark { 0.45 } else { 0.16 },
            shade_alpha: if dark { 0.36 } else { 0.14 },
        }
    }

    fn to_css(&self) -> String {
        let h = |c: Rgb| c.to_hex();
        let mut out = String::from("/* Parvaz palette — derived from the active Noctalia / system colours. */\n");

        // Standard libadwaita/GTK named colours so dialogs, menus, toasts and
        // stock widgets share the exact same palette.
        let mut defs: Vec<(&str, String)> = vec![
            ("accent_color", h(self.accent)),
            ("accent_bg_color", h(self.accent)),
            ("accent_fg_color", h(self.accent_fg)),
            ("destructive_bg_color", h(self.destructive)),
            ("destructive_fg_color", h(self.destructive_fg)),
            ("error_bg_color", h(self.error_bg)),
            ("error_fg_color", h(self.error_fg)),
            ("error_color", h(self.error)),
            ("warning_bg_color", h(self.warning_bg)),
            ("warning_fg_color", h(self.warning_fg)),
            ("warning_color", h(self.warning)),
            ("success_bg_color", h(self.success_bg)),
            ("success_fg_color", h(self.success_fg)),
            ("success_color", h(self.success)),
            ("window_bg_color", h(self.bg)),
            ("window_fg_color", h(self.fg)),
            ("view_bg_color", h(self.view_bg)),
            ("view_fg_color", h(self.view_fg)),
            ("headerbar_bg_color", h(self.headerbar_bg)),
            ("headerbar_fg_color", h(self.headerbar_fg)),
            ("headerbar_backdrop_color", h(self.bg)),
            ("popover_bg_color", h(self.popover)),
            ("popover_fg_color", h(self.popover_fg)),
            ("card_bg_color", h(self.card)),
            ("card_fg_color", h(self.card_fg)),
            ("dialog_bg_color", h(self.bg)),
            ("dialog_fg_color", h(self.fg)),
            ("overview_bg_color", h(self.card)),
            ("overview_fg_color", h(self.fg)),
            ("sidebar_bg_color", h(self.sidebar)),
            ("sidebar_fg_color", h(self.sidebar_fg)),
            ("sidebar_backdrop_color", h(self.bg)),
            ("sidebar_border_color", h(self.border)),
            ("secondary_sidebar_bg_color", h(self.bg)),
            ("secondary_sidebar_fg_color", h(self.fg)),
            ("theme_selected_bg_color", h(self.accent)),
            ("theme_selected_fg_color", h(self.accent_fg)),
            ("theme_unfocused_bg_color", h(self.bg)),
            ("theme_unfocused_fg_color", h(self.fg)),
            ("theme_unfocused_selected_bg_color", h(self.accent)),
            ("theme_unfocused_selected_fg_color", h(self.accent_fg)),
            ("shade_color", format!("rgba(0, 0, 0, {:.2})", self.shade_alpha)),
        ];
        defs.sort_by_key(|(name, _)| *name);

        // Parvaz design tokens, safe to use from data/style.css.
        let tokens: &[(&str, String)] = &[
            ("parvaz_bg", h(self.bg)),
            ("parvaz_view_bg", h(self.view_bg)),
            ("parvaz_fg", h(self.fg)),
            ("parvaz_view_fg", h(self.view_fg)),
            ("parvaz_card", h(self.card)),
            ("parvaz_card_fg", h(self.card_fg)),
            ("parvaz_sidebar", h(self.sidebar)),
            ("parvaz_sidebar_fg", h(self.sidebar_fg)),
            ("parvaz_popover", h(self.popover)),
            ("parvaz_popover_fg", h(self.popover_fg)),
            ("parvaz_headerbar_bg", h(self.headerbar_bg)),
            ("parvaz_headerbar_fg", h(self.headerbar_fg)),
            ("parvaz_accent", h(self.accent)),
            ("parvaz_accent_fg", h(self.accent_fg)),
            ("parvaz_accent_container", h(self.accent_container)),
            ("parvaz_on_accent_container", h(self.on_accent_container)),
            ("parvaz_destructive", h(self.destructive)),
            ("parvaz_destructive_fg", h(self.destructive_fg)),
            ("parvaz_error", h(self.error)),
            ("parvaz_warning", h(self.warning)),
            ("parvaz_success", h(self.success)),
            ("parvaz_surface_1", h(self.surface_1)),
            ("parvaz_surface_2", h(self.surface_2)),
            ("parvaz_surface_3", h(self.surface_3)),
            ("parvaz_border", h(self.border)),
            ("parvaz_border_strong", h(self.border_strong)),
            ("parvaz_muted", h(self.muted)),
            ("parvaz_muted_2", h(self.muted_2)),
            ("parvaz_hover", h(self.hover)),
            ("parvaz_hover_strong", h(self.hover_strong)),
            ("parvaz_sel_bg", h(self.sel_bg)),
            ("parvaz_sel_bg_hover", h(self.sel_bg_hover)),
            ("parvaz_sel_border", h(self.sel_border)),
            ("parvaz_on_sel", h(self.on_sel)),
            ("parvaz_tab_bg", h(self.tab_bg)),
            ("parvaz_search_bg", h(self.search_bg)),
            ("parvaz_code_bg", h(self.code_bg)),
        ];
        for (name, value) in tokens {
            defs.push((name, value.clone()));
        }
        defs.push((
            "parvaz_shadow",
            format!("rgba(0, 0, 0, {:.2})", self.shadow_alpha),
        ));

        for (name, value) in &defs {
            out.push_str(&format!("@define-color {name} {value};\n"));
        }
        out.push('\n');
        out
    }
}

fn build_css(system_dark: bool, mode: ThemeMode) -> (String, bool) {
    let (map, hint) = match mode {
        ThemeMode::Noctalia => load_palette_source(system_dark),
        ThemeMode::Dark => (parse_colors(fallback_css(true)), Some(true)),
        ThemeMode::Light => (parse_colors(fallback_css(false)), Some(false)),
    };
    let palette = Palette::from_map(&map, hint);
    let dark = palette.dark;
    let mut css = palette.to_css();
    css.push_str(&crate::fonts::font_css());
    css.push_str(imp::APP_CSS);
    (css, dark)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
    /*
    * GTK Colors (GTK4)
    */
    @define-color accent_color #d5bbfc;
    @define-color accent_bg_color #d5bbfc;
    @define-color accent_fg_color #3a255b;
    @define-color window_bg_color #151218;
    @define-color window_fg_color #e7e0e8;
    @define-color view_bg_color #151218;
    @define-color view_fg_color #e7e0e8;
    @define-color card_bg_color #211e24;
    @define-color card_fg_color #e7e0e8;
    @define-color sidebar_bg_color #211e24;
    @define-color sidebar_fg_color #e7e0e8;
    :root {
        --warning-color: #f1b7c3;
        --warning-bg-color: #643b44;
        --success-color: #cec2db;
    }
    "#;

    #[test]
    fn color_parsing() {
        assert_eq!(Rgb::from_hex("#fff"), Some(Rgb::new(1.0, 1.0, 1.0)));
        assert_eq!(
            Rgb::from_hex("#151218"),
            Some(Rgb::new(21.0 / 255.0, 18.0 / 255.0, 24.0 / 255.0))
        );
        let c = Rgb::from_css("rgba(0, 0, 0, 0.36)").unwrap();
        assert_eq!((c.r, c.g, c.b), (0.0, 0.0, 0.0));
        assert!(Rgb::from_css("@window_bg_color").is_none());
    }

    #[test]
    fn hsl_roundtrip() {
        let c = Rgb::from_hex("#d5bbfc").unwrap();
        let (h, s, l) = c.to_hsl();
        let back = Rgb::from_hsl(h, s, l);
        assert!((back.r - c.r).abs() < 0.005);
        assert!((back.g - c.g).abs() < 0.005);
        assert!((back.b - c.b).abs() < 0.005);
        let (h2, s2, l2) = Rgb::from_hex("#ff0000").unwrap().to_hsl();
        assert!(h2.abs() < 0.01 && (s2 - 1.0).abs() < 0.01 && (l2 - 0.5).abs() < 0.01);
    }

    #[test]
    fn parses_noctalia_palette_and_derives_dark_colors() {
        let map = parse_colors(SAMPLE);
        assert_eq!(map.get("accent_bg_color").unwrap().to_hex(), "#d5bbfc");
        assert_eq!(map.get("warning_color").unwrap().to_hex(), "#f1b7c3");
        let p = Palette::from_map(&map, None);
        assert!(p.dark, "Noctalia sample is dark");
        assert_eq!(p.bg.to_hex(), "#151218");
        assert_eq!(p.fg.to_hex(), "#e7e0e8");
        assert_eq!(p.card.to_hex(), "#211e24");
        assert_eq!(p.accent_fg.to_hex(), "#3a255b");

        // Selection container must be a rich, saturated accent-tinted purple,
        // clearly distinct from the plain card/surface.
        let (sh, ss, sl) = p.sel_bg.to_hsl();
        assert!((250.0..285.0).contains(&sh), "hue {sh} should stay lavender");
        assert!(ss > 0.30, "selection must be visibly tinted, got saturation {ss}");
        assert!((0.25..0.42).contains(&sl), "selection lightness {sl}");
        assert_ne!(p.sel_bg.to_hex(), p.card.to_hex());
        assert!(p.on_sel.luminance() > 0.6, "selected text needs high contrast");
        assert!(p.on_sel.luminance() - p.sel_bg.luminance() > 0.4);

        let css = p.to_css();
        assert!(css.contains("@define-color parvaz_accent #d5bbfc;"));
        assert!(css.contains("@define-color parvaz_sel_bg"));
        assert!(css.contains("@define-color window_bg_color #151218;"));
        assert!(css.contains("@define-color parvaz_sel_border"));
        assert!(css.contains("@define-color parvaz_on_sel"));
    }

    #[test]
    fn detects_light_palette() {
        let light = r#"
        @define-color accent_bg_color #6750a4;
        @define-color accent_fg_color #ffffff;
        @define-color window_bg_color #fdf7ff;
        @define-color window_fg_color #1d1b20;
        @define-color card_bg_color #f3edf7;
        @define-color sidebar_bg_color #f3edf7;
        "#;
        let p = Palette::from_map(&parse_colors(light), None);
        assert!(!p.dark);
        assert!(p.sel_bg.luminance() > 0.5, "light container should be pale");
        assert!(p.on_sel.luminance() < 0.2, "light on-container should be dark");
        assert!(p.shadow_alpha < 0.2);
        let css = p.to_css();
        assert!(css.contains("@define-color parvaz_bg #fdf7ff;"));
    }

    #[test]
    fn theme_mode_roundtrip_and_builtin_palettes() {
        assert_eq!(ThemeMode::from_pref("noctalia").pref(), "noctalia");
        assert_eq!(ThemeMode::from_pref("dark").pref(), "dark");
        assert_eq!(ThemeMode::from_pref("light").pref(), "light");
        assert_eq!(ThemeMode::from_pref("bogus"), ThemeMode::Noctalia);

        let (dark_css, is_dark) = build_css(false, ThemeMode::Dark);
        assert!(is_dark);
        assert!(dark_css.contains("@define-color parvaz_sel_bg"));
        let (light_css, is_light_dark) = build_css(true, ThemeMode::Light);
        assert!(!is_light_dark);
        assert!(light_css.contains("@define-color parvaz_sel_bg"));
        assert_ne!(dark_css, light_css);
    }

    #[test]
    fn fallback_palette_is_complete() {
        for dark in [true, false] {
            let p = Palette::from_map(&parse_colors(fallback_css(dark)), Some(dark));
            assert_eq!(p.dark, dark);
            let css = p.to_css();
            for name in [
                "parvaz_bg",
                "parvaz_hover",
                "parvaz_sel_bg",
                "parvaz_sel_border",
                "parvaz_border",
                "parvaz_muted",
                "parvaz_popover",
                "parvaz_code_bg",
                "parvaz_accent_container",
                "parvaz_on_accent_container",
            ] {
                assert!(css.contains(&format!("@define-color {name} ")), "missing {name}");
            }
        }
    }

    #[test]
    fn app_css_only_uses_defined_tokens() {
        // Guard against typos in data/style.css: every @parvaz_* colour used
        // there must be emitted by Palette::to_css().
        let p = Palette::from_map(&parse_colors(SAMPLE), None);
        let generated = p.to_css();
        let cleaned = strip_comments(imp::APP_CSS);
        let mut rest = cleaned.as_str();
        while let Some(pos) = rest.find("@parvaz_") {
            let tail = &rest[pos + 1..];
            let name: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            assert!(
                generated.contains(&format!("@define-color {name} ")),
                "style.css references undefined colour @{name}"
            );
            rest = &rest[pos + 1 + name.len()..];
        }
    }
}
