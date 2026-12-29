// SPDX-License-Identifier: GPL-3.0-or-later
//! Indexed search across the home folder.
//!
//! A background thread walks the home directory (without following symbolic
//! links, skipping caches and virtual filesystems) and records every path.
//! The result is cached in memory and on disk
//! (~/.cache/parvaz/home-index.txt) so later searches start instantly while a
//! fresh walk refreshes the index.

use crate::model;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name_norm: String,
    pub is_dir: bool,
}

#[derive(Default)]
struct State {
    entries: Arc<Vec<Entry>>,
    built_at: Option<SystemTime>,
    building: bool,
    loaded_disk: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

const MAX_ENTRIES: usize = 400_000;
const MAX_DEPTH: usize = 24;
const CACHE_HEADER: &str = "# parvaz index v2";

fn cache_file() -> PathBuf {
    gtk::glib::user_cache_dir().join("parvaz").join("home-index.txt")
}

fn skip_dir(name: &str) -> bool {
    matches!(
        name,
        "node_modules" | ".cache" | ".git" | "__pycache__" | ".venv" | "venv" | ".cargo" | ".rustup"
    )
}

/// Walk root and collect entries.
pub fn walk(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for item in rd.flatten() {
            if out.len() >= MAX_ENTRIES {
                return out;
            }
            let name = item.file_name().to_string_lossy().to_string();
            let Ok(ft) = item.file_type() else { continue };
            let path = item.path();
            let is_dir = if ft.is_symlink() {
                false
            } else {
                ft.is_dir()
            };
            if is_dir && depth < MAX_DEPTH && !skip_dir(&name) {
                stack.push((path.clone(), depth + 1));
            }
            out.push(Entry {
                name_norm: model::normalize_search(&name),
                path,
                is_dir,
            });
        }
    }
    out
}

fn escape_cache_path(path: &Path) -> String {
    if let Some(s) = path.to_str() {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                _ => out.push(c),
            }
        }
        return out;
    }
    // Non-UTF-8 Unix path: encode raw bytes so the cache line survives.
    let mut out = String::new();
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        for &b in path.as_os_str().as_bytes() {
            match b {
                b'\\' => out.push_str("\\\\"),
                b'\t' => out.push_str("\\t"),
                b'\n' => out.push_str("\\n"),
                b'\r' => out.push_str("\\r"),
                0x20..=0x7e => out.push(b as char),
                _ => out.push_str(&format!("\\x{b:02x}")),
            }
        }
    }
    #[cfg(not(unix))]
    {
        out = escape_cache_path(Path::new(&path.to_string_lossy().into_owned()));
    }
    out
}

fn unescape_cache_path(s: &str) -> PathBuf {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= bytes.len() {
            out.push(b'\\');
            break;
        }
        match bytes[i] {
            b't' => {
                out.push(b'\t');
                i += 1;
            }
            b'n' => {
                out.push(b'\n');
                i += 1;
            }
            b'r' => {
                out.push(b'\r');
                i += 1;
            }
            b'\\' => {
                out.push(b'\\');
                i += 1;
            }
            b'x' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b'\\');
                    out.push(b'x');
                    i += 1;
                }
            }
            other => {
                out.push(b'\\');
                out.push(other);
                i += 1;
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(out))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(&out).into_owned())
    }
}

fn parse_cache_line(line: &str, escaped: bool) -> Option<Entry> {
    let (kind, raw_path) = line.split_once('\t')?;
    let path = if escaped {
        unescape_cache_path(raw_path)
    } else {
        PathBuf::from(raw_path)
    };
    let name = path.file_name()?.to_string_lossy().to_string();
    Some(Entry {
        name_norm: model::normalize_search(&name),
        path,
        is_dir: kind == "d",
    })
}

fn load_disk() -> Vec<Entry> {
    let Ok(text) = fs::read_to_string(cache_file()) else {
        return Vec::new();
    };
    let escaped = text.starts_with(CACHE_HEADER);
    text.lines()
        .skip(usize::from(escaped))
        .filter_map(|line| parse_cache_line(line, escaped))
        .collect()
}

fn save_disk(entries: &[Entry]) {
    let file = cache_file();
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut text = String::from(CACHE_HEADER);
    text.push('\n');
    for e in entries {
        text.push(if e.is_dir { 'd' } else { 'f' });
        text.push('\t');
        text.push_str(&escape_cache_path(&e.path));
        text.push('\n');
    }
    let tmp = file.with_file_name(format!(
        "home-index.tmp-{}",
        std::process::id()
    ));
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::rename(&tmp, &file);
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

/// Start building the index in the background unless a fresh one exists.
pub fn ensure_index(max_age: Duration) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(State::default);
    if !st.loaded_disk {
        st.loaded_disk = true;
        if st.entries.is_empty() {
            st.entries = Arc::new(load_disk());
        }
        // The on-disk cache is only as fresh as its modification time.
        if st.built_at.is_none() {
            st.built_at = fs::metadata(cache_file()).ok().and_then(|m| m.modified().ok());
        }
    }
    let fresh = st
        .built_at
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|age| age < max_age)
        .unwrap_or(false);
    if st.building || fresh {
        return;
    }
    st.building = true;
    drop(guard);
    std::thread::spawn(|| {
        let entries = walk(&gtk::glib::home_dir());
        save_disk(&entries);
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let st = guard.get_or_insert_with(State::default);
        st.entries = Arc::new(entries);
        st.built_at = Some(SystemTime::now());
        st.building = false;
    });
}

pub fn status() -> (usize, bool) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(State::default);
    (st.entries.len(), st.building)
}

/// Search the index. Every whitespace-separated word must occur in the name
/// (Persian-normalized, case-insensitive). Folders are listed first.
pub fn search(query: &str, limit: usize) -> Vec<Entry> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(model::normalize_search)
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    let entries = {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let st = guard.get_or_insert_with(State::default);
        if !st.loaded_disk {
            st.loaded_disk = true;
            if st.entries.is_empty() {
                st.entries = Arc::new(load_disk());
            }
        }
        st.entries.clone()
    };
    let mut hits: Vec<Entry> = entries
        .iter()
        .filter(|e| words.iter().all(|w| e.name_norm.contains(w.as_str())))
        .cloned()
        .collect();
    hits.sort_by(|a, b| {
        let a_prefix = a.name_norm.starts_with(&words[0]);
        let b_prefix = b.name_norm.starts_with(&words[0]);
        b_prefix
            .cmp(&a_prefix)
            .then(b.is_dir.cmp(&a.is_dir))
            .then(a.name_norm.len().cmp(&b.name_norm.len()))
            .then(a.path.cmp(&b.path))
    });
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_finds_nested_files_and_skips_caches() {
        let root = std::env::temp_dir().join(format!("parvaz-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::write(root.join("a/b/گزارش.txt"), b"x").unwrap();
        fs::write(root.join("top.md"), b"x").unwrap();
        fs::write(root.join("node_modules/pkg/hidden-dep.js"), b"x").unwrap();
        let entries = walk(&root);
        let names: Vec<String> = entries
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(names.contains(&"گزارش.txt".to_string()));
        assert!(names.contains(&"top.md".to_string()));
        assert!(names.contains(&"node_modules".to_string()));
        assert!(!names.contains(&"hidden-dep.js".to_string()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn skip_rules() {
        assert!(skip_dir("node_modules"));
        assert!(skip_dir(".git"));
        assert!(!skip_dir("Documents"));
        assert!(!skip_dir("target"));
    }
    #[test]
    fn cache_escapes_special_paths() {
        for raw in [
            "/tmp/a\tb\nc\\d.txt",
            "/home/کاربر/گزارش نهایی.txt",
        ] {
            let path = PathBuf::from(raw);
            let encoded = escape_cache_path(&path);
            assert!(!encoded.contains('\n'));
            assert!(!encoded.contains('\t'));
            assert_eq!(unescape_cache_path(&encoded), path);
        }
        let entry = parse_cache_line("d\t/tmp/x\\ny", true).unwrap();
        assert_eq!(entry.path, PathBuf::from("/tmp/x\ny"));
    }

    #[cfg(unix)]
    #[test]
    fn cache_escapes_non_utf8_path() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(vec![
            b'/', b't', b'm', b'p', b'/', 0xff, b'.', b't', b'x', b't',
        ]));
        let encoded = escape_cache_path(&path);
        assert_eq!(unescape_cache_path(&encoded), path);
    }

}
