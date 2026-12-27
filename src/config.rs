// SPDX-License-Identifier: GPL-3.0-or-later
//! Persistent application settings (stored as an XDG ini file).

use gtk::glib;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    List,
    Grid,
    Columns,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortColumn {
    Name,
    Size,
    Type,
    Modified,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub view: ViewMode,
    pub show_hidden: bool,
    pub preview: bool,
    pub sort_column: SortColumn,
    pub sort_desc: bool,
    pub sidebar_visible: bool,
    pub window_width: i32,
    pub window_height: i32,
    pub last_dir: PathBuf,

    // Preferences exposed in the settings window.
    pub folders_first: bool,
    pub single_click: bool,
    pub confirm_trash: bool,
    pub restore_session: bool,
    pub grid_icon_size: i32,
    /// `noctalia` (live palette) or one of the built-in `dark` / `light` palettes.
    pub theme_mode: String,
    /// `system`, `en` or `fa`.
    pub language: String,
    /// Optional custom terminal command (empty = auto-detect).
    pub terminal: String,
    pub search_subfolders: bool,

    // Sidebar folders pinned by the user.
    pub bookmarks: Vec<PathBuf>,
    // Last session (for "restore tabs on startup").
    pub session_tabs: Vec<String>,
    pub session_active: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            view: ViewMode::List,
            show_hidden: false,
            preview: false,
            sort_column: SortColumn::Name,
            sort_desc: false,
            sidebar_visible: true,
            window_width: 1180,
            window_height: 740,
            last_dir: glib::home_dir(),
            folders_first: true,
            single_click: false,
            confirm_trash: true,
            restore_session: true,
            grid_icon_size: 48,
            theme_mode: "noctalia".to_string(),
            language: "system".to_string(),
            terminal: String::new(),
            search_subfolders: false,
            bookmarks: Vec::new(),
            session_tabs: Vec::new(),
            session_active: 0,
        }
    }
}

fn decode_lines(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn encode_lines(lines: &[String]) -> String {
    lines.join("\n")
}

fn config_keyfile() -> Option<glib::KeyFile> {
    let kf = glib::KeyFile::new();
    kf.load_from_file(Config::file(), glib::KeyFileFlags::NONE)
        .ok()?;
    Some(kf)
}

impl Config {
    pub fn file() -> PathBuf {
        glib::user_config_dir().join("parvaz").join("settings.ini")
    }

    /// Language preference stored on disk (`system`, `en` or `fa`), if any.
    /// Read directly so `i18n::init()` can run before the full config load.
    pub fn stored_language() -> Option<String> {
        let kf = config_keyfile()?;
        kf.string("main", "language").ok().map(|s| s.to_string())
    }

    /// Theme palette preference stored on disk, if any.
    pub fn stored_theme_mode() -> String {
        config_keyfile()
            .and_then(|kf| kf.string("main", "theme-mode").ok().map(|s| s.to_string()))
            .filter(|s| s == "dark" || s == "light")
            .unwrap_or_else(|| "noctalia".to_string())
    }

    pub fn load() -> Self {
        match config_keyfile() {
            Some(kf) => Self::from_keyfile(&kf),
            None => Self::default(),
        }
    }

    /// Build a configuration from an already loaded ini file. Missing keys
    /// keep their defaults, so files written by older Parvaz versions remain
    /// valid.
    fn from_keyfile(kf: &glib::KeyFile) -> Self {
        let mut cfg = Self::default();
        let get_str = |key: &str| kf.string("main", key).ok().map(|s| s.to_string());

        if let Some(v) = get_str("view") {
            cfg.view = match v.as_str() {
                "grid" => ViewMode::Grid,
                "columns" => ViewMode::Columns,
                _ => ViewMode::List,
            };
        }
        if let Ok(b) = kf.boolean("main", "show-hidden") {
            cfg.show_hidden = b;
        }
        if let Ok(b) = kf.boolean("main", "preview") {
            cfg.preview = b;
        }
        if let Some(v) = get_str("sort-column") {
            cfg.sort_column = match v.as_str() {
                "size" => SortColumn::Size,
                "type" => SortColumn::Type,
                "modified" => SortColumn::Modified,
                _ => SortColumn::Name,
            };
        }
        if let Ok(b) = kf.boolean("main", "sort-desc") {
            cfg.sort_desc = b;
        }
        if let Ok(b) = kf.boolean("main", "sidebar-visible") {
            cfg.sidebar_visible = b;
        }
        if let Ok(v) = kf.integer("main", "window-width") {
            if (520..=6000).contains(&v) {
                cfg.window_width = v as i32;
            }
        }
        if let Ok(v) = kf.integer("main", "window-height") {
            if (360..=4000).contains(&v) {
                cfg.window_height = v as i32;
            }
        }
        if let Some(v) = get_str("last-dir") {
            let p = PathBuf::from(v);
            if p.is_dir() {
                cfg.last_dir = p;
            }
        }

        if let Ok(b) = kf.boolean("main", "folders-first") {
            cfg.folders_first = b;
        }
        if let Ok(b) = kf.boolean("main", "single-click") {
            cfg.single_click = b;
        }
        if let Ok(b) = kf.boolean("main", "confirm-trash") {
            cfg.confirm_trash = b;
        }
        if let Ok(b) = kf.boolean("main", "restore-session") {
            cfg.restore_session = b;
        }
        if let Ok(v) = kf.integer("main", "grid-icon-size") {
            if (32..=96).contains(&v) {
                cfg.grid_icon_size = v as i32;
            }
        }
        if let Some(v) = get_str("theme-mode") {
            if v == "noctalia" || v == "dark" || v == "light" {
                cfg.theme_mode = v;
            }
        }
        if let Some(v) = get_str("language") {
            if v == "en" || v == "fa" {
                cfg.language = v;
            }
        }
        if let Some(v) = get_str("terminal") {
            cfg.terminal = v;
        }
        if let Ok(b) = kf.boolean("main", "search-subfolders") {
            cfg.search_subfolders = b;
        }
        if let Ok(v) = kf.string("main", "bookmarks") {
            cfg.bookmarks = decode_lines(&v).into_iter().map(PathBuf::from).collect();
        }
        if let Ok(v) = kf.string("main", "session-tabs") {
            cfg.session_tabs = decode_lines(&v);
        }
        if let Ok(v) = kf.integer("main", "session-active") {
            cfg.session_active = v.max(0) as usize;
        }
        cfg
    }

    pub fn save(&self) {
        let path = Self::file();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let kf = glib::KeyFile::new();
        self.write_keyfile(&kf);
        let _ = kf.save_to_file(&path);
    }

    fn write_keyfile(&self, kf: &glib::KeyFile) {
        kf.set_string("main", "view", match self.view {
            ViewMode::List => "list",
            ViewMode::Grid => "grid",
            ViewMode::Columns => "columns",
        });
        kf.set_boolean("main", "show-hidden", self.show_hidden);
        kf.set_boolean("main", "preview", self.preview);
        kf.set_string("main", "sort-column", match self.sort_column {
            SortColumn::Name => "name",
            SortColumn::Size => "size",
            SortColumn::Type => "type",
            SortColumn::Modified => "modified",
        });
        kf.set_boolean("main", "sort-desc", self.sort_desc);
        kf.set_boolean("main", "sidebar-visible", self.sidebar_visible);
        kf.set_integer("main", "window-width", self.window_width);
        kf.set_integer("main", "window-height", self.window_height);
        kf.set_string("main", "last-dir", &self.last_dir.to_string_lossy());

        kf.set_boolean("main", "folders-first", self.folders_first);
        kf.set_boolean("main", "single-click", self.single_click);
        kf.set_boolean("main", "confirm-trash", self.confirm_trash);
        kf.set_boolean("main", "restore-session", self.restore_session);
        kf.set_integer("main", "grid-icon-size", self.grid_icon_size);
        kf.set_string("main", "theme-mode", &self.theme_mode);
        kf.set_string("main", "language", &self.language);
        kf.set_string("main", "terminal", &self.terminal);
        kf.set_boolean("main", "search-subfolders", self.search_subfolders);

        let bookmarks: Vec<String> = self
            .bookmarks
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        kf.set_string("main", "bookmarks", &encode_lines(&bookmarks));
        kf.set_string("main", "session-tabs", &encode_lines(&self.session_tabs));
        kf.set_integer("main", "session-active", self.session_active as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_list_roundtrip() {
        let items = vec![
            "/home/user/Projects".to_string(),
            "/tmp/a b".to_string(),
            "/tmp/سلام".to_string(),
        ];
        let encoded = encode_lines(&items);
        assert_eq!(decode_lines(&encoded), items);
        assert!(decode_lines("  \n\n ").is_empty());
    }

    #[test]
    fn config_keyfile_roundtrip() {
        let mut cfg = Config::default();
        cfg.view = ViewMode::Grid;
        cfg.show_hidden = true;
        cfg.preview = true;
        cfg.sort_column = SortColumn::Modified;
        cfg.sort_desc = true;
        cfg.folders_first = false;
        cfg.single_click = true;
        cfg.confirm_trash = false;
        cfg.restore_session = false;
        cfg.grid_icon_size = 72;
        cfg.theme_mode = "light".to_string();
        cfg.language = "fa".to_string();
        cfg.terminal = "kitty --single-instance".to_string();
        cfg.search_subfolders = true;
        cfg.bookmarks = vec![
            PathBuf::from("/tmp/Projects"),
            PathBuf::from("/tmp/سلام"),
        ];
        cfg.session_tabs = vec![
            "/tmp/Projects".to_string(),
            "trash".to_string(),
        ];
        cfg.session_active = 1;

        let kf = glib::KeyFile::new();
        cfg.write_keyfile(&kf);
        let text = kf.to_data();
        let parsed = glib::KeyFile::new();
        parsed.load_from_data(&text, glib::KeyFileFlags::NONE).unwrap();
        let back = Config::from_keyfile(&parsed);

        assert_eq!(back.view, ViewMode::Grid);
        assert!(back.show_hidden && back.preview && back.sort_desc);
        assert_eq!(back.sort_column, SortColumn::Modified);
        assert!(!back.folders_first && back.single_click && !back.confirm_trash);
        assert!(!back.restore_session);
        assert_eq!(back.grid_icon_size, 72);
        assert_eq!(back.theme_mode, "light");
        assert_eq!(back.language, "fa");
        assert_eq!(back.terminal, "kitty --single-instance");
        assert!(back.search_subfolders);
        assert_eq!(back.bookmarks, cfg.bookmarks);
        assert_eq!(back.session_tabs, cfg.session_tabs);
        assert_eq!(back.session_active, 1);
    }

    #[test]
    fn old_keyfile_without_new_keys_keeps_defaults() {
        let kf = glib::KeyFile::new();
        kf.load_from_data(
            "[main]\nview=grid\nshow-hidden=true\nwindow-width=900\n",
            glib::KeyFileFlags::NONE,
        )
        .unwrap();
        let cfg = Config::from_keyfile(&kf);
        assert_eq!(cfg.view, ViewMode::Grid);
        assert!(cfg.show_hidden);
        assert_eq!(cfg.window_width, 900);
        assert_eq!(cfg.theme_mode, "noctalia");
        assert_eq!(cfg.language, "system");
        assert!(cfg.confirm_trash && cfg.restore_session);
        assert_eq!(cfg.grid_icon_size, 48);
        assert!(cfg.bookmarks.is_empty());
    }

    #[test]
    fn default_preferences_are_sensible() {
        let cfg = Config::default();
        assert!(cfg.folders_first);
        assert!(!cfg.single_click);
        assert!(cfg.confirm_trash);
        assert!(cfg.restore_session);
        assert_eq!(cfg.grid_icon_size, 48);
        assert_eq!(cfg.theme_mode, "noctalia");
        assert_eq!(cfg.language, "system");
        assert!(cfg.terminal.is_empty());
        assert!(cfg.bookmarks.is_empty());
    }
}
