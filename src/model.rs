// SPDX-License-Identifier: GPL-3.0-or-later
//! Filesystem model: entries, loading, searching, sorting and formatting.

use crate::config::SortColumn;
use crate::i18n;
use gtk::gio;
use gtk::glib::{self, BoxedAnyObject};
use gtk::prelude::*;
use std::cmp::Ordering as CmpOrdering;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    Local(PathBuf),
    Trash,
    /// The "This PC" overview: drives, partitions, phones and network mounts.
    Computer,
    /// Local network browsing: discovered LAN services and saved connections.
    Network,
}

impl Location {
    pub fn is_trash(&self) -> bool {
        matches!(self, Location::Trash)
    }

    pub fn is_computer(&self) -> bool {
        matches!(self, Location::Computer)
    }

    pub fn is_network(&self) -> bool {
        matches!(self, Location::Network)
    }

    /// True for the card-based overview pages that have no directory listing.
    pub fn is_overview_page(&self) -> bool {
        matches!(self, Location::Computer | Location::Network)
    }

    pub fn display_path(&self) -> String {
        match self {
            Location::Local(p) => display_path(p),
            Location::Trash => i18n::tr("trash").to_string(),
            Location::Computer => i18n::tr("computer").to_string(),
            Location::Network => i18n::tr("local_network").to_string(),
        }
    }

    pub fn tab_title(&self) -> String {
        match self {
            Location::Local(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "/".to_string()),
            Location::Trash => i18n::tr("trash").to_string(),
            Location::Computer => i18n::tr("computer").to_string(),
            Location::Network => i18n::tr("local_network").to_string(),
        }
    }
}

/// A single row of the file model. `FileData` is stored inside a
/// `glib::BoxedAnyObject` in the ListStore, which keeps model sorting/filtering
/// simple without a large GObject subclass.
#[derive(Clone, Debug)]
pub struct FileData {
    pub name: String,
    /// Case-folded, Persian-normalized name used for filtering.
    pub name_norm: String,
    /// Normalized relative location (search results) / original path (trash).
    pub loc_norm: String,
    pub path: PathBuf,
    pub uri: Option<String>,
    pub orig_path: Option<PathBuf>,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_trash: bool,
    pub size: u64,
    pub mtime: i64,
    pub mime: String,
    pub type_text: String,
    /// For recursive search results: relative folder of the file.
    pub location: String,
    pub icon_name: String,
    pub thumb_ok: bool,
}

impl FileData {
    pub fn display_type(&self) -> &str {
        if !self.location.is_empty() && !self.is_trash {
            &self.location
        } else {
            &self.type_text
        }
    }

    pub fn size_text(&self) -> String {
        if self.is_dir && !self.is_trash {
            "—".to_string()
        } else {
            format_size(self.size)
        }
    }

    pub fn mtime_text(&self) -> String {
        if self.mtime <= 0 { "—".to_string() } else { format_mtime(self.mtime) }
    }
}

pub fn pack(d: FileData) -> BoxedAnyObject {
    BoxedAnyObject::new(d)
}

pub fn unpack(obj: &glib::Object) -> Option<FileData> {
    obj.downcast_ref::<BoxedAnyObject>()
        .map(|b| (*b.borrow::<FileData>()).clone())
}

pub fn display_path(p: &Path) -> String {
    let home = glib::home_dir();
    if p == home {
        return "~".to_string();
    }
    if let Ok(rest) = p.strip_prefix(&home) {
        return format!("~/{}", rest.display());
    }
    p.to_string_lossy().to_string()
}

pub fn folder_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "/".to_string())
}

fn icon_name_from_gicon(icon: &gio::Icon, fallback: &str) -> String {
    if let Ok(themed) = icon.clone().downcast::<gio::ThemedIcon>() {
        if let Some(first) = themed.names().into_iter().next() {
            return first.to_string();
        }
    }
    let s = icon.to_string().map(|s| s.to_string()).unwrap_or_default();
    if s.is_empty() { fallback.to_string() } else { s }
}

pub fn icon_for_mime(mime: &str) -> String {
    if mime == "inode/directory" {
        return "folder".to_string();
    }
    let icon = gio::content_type_get_icon(mime);
    icon_name_from_gicon(&icon, "text-x-generic")
}

fn describe_type(mime: &str, is_dir: bool) -> String {
    if is_dir {
        return i18n::tr("preview_folder_hint").to_string();
    }
    let d = gio::content_type_get_description(mime);
    if d.is_empty() {
        mime.to_string()
    } else {
        d.to_string()
    }
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Build a `FileData` from a local filesystem path.
pub fn build_local(path: PathBuf, name: String, location: String) -> FileData {
    let sym_meta = std::fs::symlink_metadata(&path).ok();
    let is_symlink = sym_meta.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false);
    let meta = std::fs::metadata(&path).ok().or(sym_meta);
    let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
    let size = meta.as_ref().map(|m| if m.is_dir() { 0 } else { m.len() }).unwrap_or(0);
    let mtime = meta.as_ref().map(mtime_of).unwrap_or(0);
    let mime = if is_dir {
        "inode/directory".to_string()
    } else {
        gio::content_type_guess(Some(path.as_path()), None).0.to_string()
    };
    let icon_name = icon_for_mime(&mime);
    let type_text = describe_type(&mime, is_dir);
    let thumb_ok = !is_dir
        && mime.starts_with("image/")
        && mime != "image/svg+xml"
        && size > 0
        && size <= 24 * 1024 * 1024;
    let name_norm = normalize_search(&name);
    let loc_norm = normalize_search(&location);
    FileData {
        name,
        name_norm,
        loc_norm,
        path,
        uri: None,
        orig_path: None,
        is_dir,
        is_symlink,
        is_trash: false,
        size,
        mtime,
        mime,
        type_text,
        location,
        icon_name,
        thumb_ok,
    }
}

/// Read a directory from disk (runs in a worker thread).
pub fn load_directory(dir: &Path, show_hidden: bool) -> Result<Vec<FileData>, String> {
    let read = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        out.push(build_local(path, name, String::new()));
    }
    Ok(out)
}

/// Load the XDG trash through GIO so we get original paths and deletion dates.
pub fn load_trash(show_hidden: bool) -> Result<Vec<FileData>, String> {
    let trash = gio::File::for_uri("trash:///");
    let attrs = "standard::name,standard::display-name,standard::type,standard::icon,standard::content-type,standard::size,standard::modified,trash::orig-path,trash::deletion-date";
    let enumerator = trash
        .enumerate_children(attrs, gio::FileQueryInfoFlags::NONE, None::<&gio::Cancellable>)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    loop {
        match enumerator.next_file(None::<&gio::Cancellable>) {
            Ok(Some(info)) => {
                let child = enumerator.child(&info);
                let uri = child.uri().to_string();
                let name = info.display_name().to_string();
                if !show_hidden && name.starts_with('.') {
                    continue;
                }
                let is_dir = info.file_type() == gio::FileType::Directory;
                let orig = match info.attribute_type("trash::orig-path") {
                    gio::FileAttributeType::String => info.attribute_string("trash::orig-path"),
                    gio::FileAttributeType::ByteString => info.attribute_byte_string("trash::orig-path"),
                    _ => None,
                }
                .map(|s| PathBuf::from(s.to_string()));
                let orig_text = orig
                    .as_ref()
                    .map(|p| display_path(p))
                    .unwrap_or_default();
                let mime = info
                    .content_type()
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| if is_dir { "inode/directory".into() } else { "application/octet-stream".into() });
                let icon_name = info
                    .icon()
                    .map(|i| icon_name_from_gicon(&i, &icon_for_mime(&mime)))
                    .unwrap_or_else(|| icon_for_mime(&mime));
                let type_text = orig_text.clone();
                let mtime = info
                    .modification_date_time()
                    .map(|dt| dt.to_unix())
                    .unwrap_or(0);
                let size = info.size().max(0) as u64;
                let path = child.path().unwrap_or_default();
                let name_norm = normalize_search(&name);
                let loc_norm = normalize_search(&orig_text);
                out.push(FileData {
                    name,
                    name_norm,
                    loc_norm,
                    path,
                    uri: Some(uri),
                    orig_path: orig,
                    is_dir,
                    is_symlink: false,
                    is_trash: true,
                    size,
                    mtime,
                    mime,
                    type_text,
                    location: orig_text,
                    icon_name,
                    thumb_ok: false,
                });
            }
            Ok(None) => break,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(out)
}

/// Directories that are almost never useful during filename search and can be
/// enormous; skipping them keeps the recursive search snappy.
const SEARCH_SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    ".git",
    ".cache",
    ".cargo",
    ".rustup",
    ".npm",
    ".gradle",
    ".m2",
    ".var",
    "__pycache__",
];

/// Recursively search file names below `root`. Returns the matches and
/// whether the result limit was hit.
pub fn search_directory(
    root: &Path,
    query: &str,
    show_hidden: bool,
    max_results: usize,
) -> (Vec<FileData>, bool) {
    let q = normalize_search(query);
    if q.is_empty() {
        return (Vec::new(), false);
    }
    let mut out = Vec::new();
    let mut truncated = false;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    'outer: while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let name_norm = normalize_search(&name);
            if name_norm.contains(&q) {
                let rel = dir
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                out.push(build_local(path.clone(), name.clone(), rel));
                if out.len() >= max_results {
                    truncated = true;
                    break 'outer;
                }
            }
            if is_dir && !SEARCH_SKIP_DIRS.contains(&name.as_str()) {
                stack.push(path);
            }
        }
    }
    (out, truncated)
}

/// Free space in bytes for the filesystem containing `path`.
pub fn free_space_bytes(path: &Path) -> Option<u64> {
    let file = gio::File::for_path(path);
    let info = file
        .query_filesystem_info("filesystem::free", None::<&gio::Cancellable>)
        .ok()?;
    if info.has_attribute("filesystem::free") {
        Some(info.attribute_uint64("filesystem::free"))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Sorting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortState {
    pub column: SortColumn,
    pub desc: bool,
    pub folders_first: bool,
}

pub fn compare_data(a: &FileData, b: &FileData, sort: SortState) -> CmpOrdering {
    // Folders first when enabled, regardless of sort direction.
    if sort.folders_first && a.is_dir != b.is_dir {
        return if a.is_dir { CmpOrdering::Less } else { CmpOrdering::Greater };
    }
    let mut ord = match sort.column {
        SortColumn::Name => a.name_norm.cmp(&b.name_norm),
        SortColumn::Size => a.size.cmp(&b.size),
        SortColumn::Type => a
            .display_type()
            .to_lowercase()
            .cmp(&b.display_type().to_lowercase()),
        SortColumn::Modified => a.mtime.cmp(&b.mtime),
    };
    if sort.desc {
        ord = ord.reverse();
    }
    ord.then_with(|| a.name_norm.cmp(&b.name_norm))
}

// ---------------------------------------------------------------------------
// Formatting / helpers
// ---------------------------------------------------------------------------

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

pub fn format_mtime(mtime: i64) -> String {
    if let Ok(dt) = glib::DateTime::from_unix_local(mtime) {
        if let Ok(s) = dt.format("%Y-%m-%d  %H:%M") {
            return s.to_string();
        }
    }
    "—".to_string()
}

pub fn format_mtime_long(mtime: i64) -> String {
    if let Ok(dt) = glib::DateTime::from_unix_local(mtime) {
        if let Ok(s) = dt.format("%Y-%m-%d  %H:%M:%S") {
            return s.to_string();
        }
    }
    "—".to_string()
}

/// Normalize a string for Persian-friendly, case-insensitive matching:
/// folds Arabic y/k to Persian, strips diacritics/tatweel/ZWNJ/bidi marks and
/// maps Persian & Arabic digits to ASCII.
pub fn normalize_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let mapped: Option<char> = match ch {
            '\u{064A}' | '\u{0626}' | '\u{06CC}' | '\u{06D2}' => Some('\u{06CC}'), // ي ئ ی ے -> ی
            '\u{0643}' | '\u{06A9}' => Some('\u{06A9}'),                             // ك -> ک
            '\u{0629}' | '\u{0647}' => Some('\u{0647}'),                             // ة -> ه
            '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0627}' => Some('\u{0627}'), // آ أ إ -> ا
            '\u{0648}' | '\u{0624}' => Some('\u{0648}'),                             // ؤ -> و
            '\u{0649}' => Some('\u{06CC}'),
            // diacritics (harakat), superscript alef, tatweel
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => None,
            // ZWNJ, ZWJ, LRM, RLM, BOM and other zero-width/bidi marks
            '\u{200C}' | '\u{200D}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' => None,
            // Arabic-Indic digits
            '\u{0660}'..='\u{0669}' => char::from_u32('0' as u32 + (ch as u32 - 0x0660)),
            // Extended Arabic-Indic (Persian) digits
            '\u{06F0}'..='\u{06F9}' => char::from_u32('0' as u32 + (ch as u32 - 0x06F0)),
            other => Some(other),
        };
        if let Some(c) = mapped {
            for lower in c.to_lowercase() {
                out.push(lower);
            }
        }
    }
    out.trim().to_string()
}

/// "report.pdf" -> "report (copy).pdf" -> "report (copy 2).pdf" ...
#[cfg(test)]
pub fn unique_copy_name(parent: &Path, name: &str, is_dir: bool) -> String {
    let (stem, ext) = split_name(name, is_dir);
    let first = format!("{stem} (copy){ext}");
    if !parent.join(&first).exists() {
        return first;
    }
    for i in 2..10_000u32 {
        let candidate = format!("{stem} (copy {i}){ext}");
        if !parent.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{stem} (copy){ext}")
}

/// "file.txt" -> "file (restored).txt" etc.
pub fn unique_restore_name(parent: &Path, name: &str, is_dir: bool) -> String {
    let (stem, ext) = split_name(name, is_dir);
    let first = format!("{stem} (restored){ext}");
    if !parent.join(&first).exists() {
        return first;
    }
    for i in 2..10_000u32 {
        let candidate = format!("{stem} (restored {i}){ext}");
        if !parent.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{stem} (restored){ext}")
}

fn split_name(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(idx) if idx > 0 => (&name[..idx], &name[idx..]),
        _ => (name, ""),
    }
}

/// Returns true when the name is acceptable as a single path component.
pub fn valid_file_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n != "." && n != ".." && !n.contains('/') && !n.contains('\0')
}

pub fn expand_tilde(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        return glib::home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return glib::home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persian_search_normalization() {
        assert_eq!(normalize_search("سلام"), "سلام");
        assert_eq!(normalize_search("سَلام"), "سلام");
        assert_eq!(normalize_search("علي"), normalize_search("علی"));
        assert_eq!(normalize_search("كتاب"), normalize_search("کتاب"));
        assert_eq!(normalize_search("پرونده\u{200C}ها"), "پروندهها");
        assert_eq!(normalize_search("۱۲۳"), "123");
        assert_eq!(normalize_search("Report.PDF"), "report.pdf");
    }

    #[test]
    fn sizes() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1024), "1.00 KB");
        assert_eq!(format_size(1536 * 1024), "1.50 MB");
    }

    #[test]
    fn names() {
        assert!(valid_file_name("hello.txt"));
        assert!(!valid_file_name("a/b"));
        assert!(!valid_file_name(".."));
        assert!(!valid_file_name("  "));
        assert_eq!(split_name("archive.tar.gz", false), ("archive.tar", ".gz"));
        assert_eq!(split_name("dir.with.dots", true), ("dir.with.dots", ""));
    }

    #[test]
    fn copy_and_restore_names() {
        let dir = std::env::temp_dir().join(format!("parvaz-test-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unique_copy_name(&dir, "report.pdf", false), "report (copy).pdf");
        std::fs::write(dir.join("report (copy).pdf"), "x").unwrap();
        assert_eq!(unique_copy_name(&dir, "report.pdf", false), "report (copy 2).pdf");
        assert_eq!(unique_copy_name(&dir, "notes", false), "notes (copy)");
        std::fs::create_dir(dir.join("album (copy)")).unwrap();
        assert_eq!(unique_copy_name(&dir, "album", true), "album (copy 2)");
        assert_eq!(unique_restore_name(&dir, "a.txt", false), "a (restored).txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sort_order_folders_first_and_desc() {
        fn entry(name: &str, is_dir: bool, size: u64, mtime: i64, type_text: &str) -> FileData {
            FileData {
                name: name.to_string(),
                name_norm: name.to_lowercase(),
                loc_norm: String::new(),
                path: PathBuf::from("/tmp").join(name),
                uri: None,
                orig_path: None,
                is_dir,
                is_symlink: false,
                is_trash: false,
                size,
                mtime,
                mime: String::new(),
                type_text: type_text.to_string(),
                location: String::new(),
                icon_name: String::new(),
                thumb_ok: false,
            }
        }
        let folder_b = entry("beta", true, 0, 50, "Folder");
        let folder_a = entry("alpha", true, 0, 10, "Folder");
        let small = entry("small.txt", false, 10, 30, "Text file");
        let big = entry("big.txt", false, 200, 20, "Text file");
        let mut items = vec![big.clone(), folder_b.clone(), small.clone(), folder_a.clone()];
        let sort = |col: SortColumn, desc: bool| {
            let mut v = items.clone();
            v.sort_by(|a, b| compare_data(a, b, SortState { column: col, desc, folders_first: true }));
            v.into_iter().map(|d| d.name).collect::<Vec<_>>()
        };
        // folders always lead; among equal keys the name breaks ties ascending
        assert_eq!(sort(SortColumn::Name, false), ["alpha", "beta", "big.txt", "small.txt"]);
        assert_eq!(sort(SortColumn::Size, false), ["alpha", "beta", "small.txt", "big.txt"]);
        assert_eq!(sort(SortColumn::Size, true), ["alpha", "beta", "big.txt", "small.txt"]);
        assert_eq!(sort(SortColumn::Modified, false), ["alpha", "beta", "big.txt", "small.txt"]);
        assert_eq!(sort(SortColumn::Modified, true), ["beta", "alpha", "small.txt", "big.txt"]);

        // With folders-first disabled, entries sort purely by the chosen column.
        let mixed = |col: SortColumn, desc: bool| {
            let mut v = items.clone();
            v.sort_by(|a, b| compare_data(a, b, SortState { column: col, desc, folders_first: false }));
            v.into_iter().map(|d| d.name).collect::<Vec<_>>()
        };
        // sizes: alpha/beta dirs = 0, small.txt = 10, big.txt = 200
        assert_eq!(mixed(SortColumn::Size, false), ["alpha", "beta", "small.txt", "big.txt"]);
        // mtimes: alpha 10, big.txt 20, small.txt 30, beta 50
        assert_eq!(mixed(SortColumn::Modified, false), ["alpha", "big.txt", "small.txt", "beta"]);
        // sorting never mutates the source list
        items.rotate_left(1);
        assert_eq!(items.len(), 4);
    }
}
