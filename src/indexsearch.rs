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

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(State::default);
    f(st)
}

const MAX_ENTRIES: usize = 400_000;
const MAX_DEPTH: usize = 24;

fn cache_file() -> PathBuf {
    gtk::glib::user_cache_dir().join("parvaz").join("home-index.txt")
}

fn skip_dir(name: &str) -> bool {
    matches!(
        name,
        "node_modules" | ".cache" | ".git" | "__pycache__" | ".venv" | "venv" | ".cargo" | ".rustup" | "target"
    ) && name != "target"
        || matches!(name, "node_modules" | ".cache" | ".git" | "__pycache__" | ".venv" | "venv" | ".cargo" | ".rustup")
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

fn load_disk() -> Vec<Entry> {
    let Ok(text) = fs::read_to_string(cache_file()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (kind, path) = line.split_once('\t')?;
            let path = PathBuf::from(path);
            let name = path.file_name()?.to_string_lossy().to_string();
            Some(Entry {
                name_norm: model::normalize_search(&name),
                path,
                is_dir: kind == "d",
            })
        })
        .collect()
}

fn save_disk(entries: &[Entry]) {
    let file = cache_file();
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut text = String::new();
    for e in entries {
        text.push(if e.is_dir { 'd' } else { 'f' });
        text.push('\t');
        text.push_str(&e.path.to_string_lossy());
        text.push('\n');
    }
    let tmp = file.with_extension("tmp");
    if fs::write(&tmp, text).is_ok() {
        let _ = fs::rename(&tmp, &file);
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
    drop(st);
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
}
