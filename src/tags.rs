// SPDX-License-Identifier: GPL-3.0-or-later
//! User tags and star ratings for files and folders.
//!
//! Stored in `~/.local/share/parvaz/tags.tsv`, one record per line:
//! `<rating>\t<tag1,tag2>\t<path>`. Paths are escaped so tabs, newlines and
//! backslashes survive a round trip. Nothing is written into the files
//! themselves, so tagging works on read-only media too.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The tag database, decoded once and cached for the process lifetime so the
/// list view can look up badges per row without re-reading the file each
/// time. `save` refreshes the cache; the file is read again only on first use.
static CACHE: OnceLock<Mutex<Option<BTreeMap<PathBuf, Meta>>>> = OnceLock::new();

fn cache_lock() -> std::sync::MutexGuard<'static, Option<BTreeMap<PathBuf, Meta>>> {
    CACHE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn read_disk() -> BTreeMap<PathBuf, Meta> {
    fs::read_to_string(store_path())
        .map(|s| decode(&s))
        .unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub tags: Vec<String>,
    /// 0 = unrated, otherwise 1..=5.
    pub rating: u8,
}

impl Meta {
    pub fn is_empty(&self) -> bool {
        self.tags.is_empty() && self.rating == 0
    }

    /// Short label such as "کار ★★★".
    pub fn badge(&self) -> String {
        let mut parts = Vec::new();
        if !self.tags.is_empty() {
            parts.push(self.tags.join("، "));
        }
        if self.rating > 0 {
            parts.push(stars(self.rating));
        }
        parts.join("  ")
    }
}

pub fn stars(rating: u8) -> String {
    let r = rating.min(5) as usize;
    format!("{}{}", "★".repeat(r), "☆".repeat(5 - r))
}

pub fn store_path() -> PathBuf {
    gtk::glib::user_data_dir().join("parvaz").join("tags.tsv")
}

fn escape(s: &str) -> String {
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
    out
}

fn unescape_path(s: &str) -> PathBuf {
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

fn escape_path(path: &Path) -> String {
    if let Some(s) = path.to_str() {
        return escape(s);
    }
    // Non-UTF-8 path (possible on Unix): escape raw bytes so the exact path
    // survives a save/load round trip. Printable ASCII stays readable.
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
        out
    }
    #[cfg(not(unix))]
    {
        escape(&path.to_string_lossy())
    }
}

/// Split user input ("کار، مهم, فوری") into clean, de-duplicated tags.
pub fn parse_tags(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in input.split([',', '،', ';']) {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if !out.iter().any(|e| e == t) {
            out.push(t.to_string());
        }
    }
    out
}

pub fn decode(raw: &str) -> BTreeMap<PathBuf, Meta> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let (Some(r), Some(t), Some(p)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let rating = r.trim().parse::<u8>().unwrap_or(0).min(5);
        let tags = parse_tags(t);
        let path = unescape_path(p);
        let meta = Meta { tags, rating };
        if !meta.is_empty() {
            map.insert(path, meta);
        }
    }
    map
}

pub fn encode(map: &BTreeMap<PathBuf, Meta>) -> String {
    let mut out = String::new();
    for (path, meta) in map {
        if meta.is_empty() {
            continue;
        }
        out.push_str(&meta.rating.to_string());
        out.push('\t');
        out.push_str(&meta.tags.join(","));
        out.push('\t');
        out.push_str(&escape_path(path));
        out.push('\n');
    }
    out
}

pub fn load() -> BTreeMap<PathBuf, Meta> {
    let mut guard = cache_lock();
    if let Some(map) = guard.as_ref() {
        return map.clone();
    }
    let map = read_disk();
    *guard = Some(map.clone());
    map
}

pub fn save(map: &BTreeMap<PathBuf, Meta>) -> Result<(), String> {
    let path = store_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tsv.tmp");
    fs::write(&tmp, encode(map)).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    // Keep the in-memory cache in sync with what was just written.
    let mut guard = cache_lock();
    *guard = Some(map.clone());
    Ok(())
}

pub fn get(path: &Path) -> Meta {
    let mut guard = cache_lock();
    if guard.is_none() {
        *guard = Some(read_disk());
    }
    guard
        .as_ref()
        .and_then(|m| m.get(path))
        .cloned()
        .unwrap_or_default()
}

/// Set the same tags and rating on every path (empty tags + rating 0 clears).
pub fn set_many(paths: &[PathBuf], meta: &Meta) -> Result<(), String> {
    let mut map = load();
    for p in paths {
        if meta.is_empty() {
            map.remove(p);
        } else {
            map.insert(p.clone(), meta.clone());
        }
    }
    save(&map)
}

/// Every distinct tag in use, sorted.
pub fn all_tags() -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for meta in load().values() {
        for t in &meta.tags {
            if !tags.contains(t) {
                tags.push(t.clone());
            }
        }
    }
    tags.sort();
    tags
}

/// Paths carrying `tag` (case-insensitive), optionally with rating >= min.
pub fn paths_with_tag(tag: &str, min_rating: u8) -> Vec<(PathBuf, Meta)> {
    let want = tag.trim().to_lowercase();
    load()
        .into_iter()
        .filter(|(_, m)| {
            m.rating >= min_rating
                && (want.is_empty() || m.tags.iter().any(|t| t.to_lowercase() == want))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_special_characters() {
        let mut map = BTreeMap::new();
        map.insert(
            PathBuf::from("/tmp/a\tb\nc\\d فایل.txt"),
            Meta { tags: vec!["کار".into(), "مهم".into()], rating: 4 },
        );
        map.insert(PathBuf::from("/home/x"), Meta { tags: vec![], rating: 2 });
        let encoded = encode(&map);
        assert_eq!(encoded.lines().count(), 2);
        assert_eq!(decode(&encoded), map);
    }

    #[test]
    fn parses_persian_and_latin_commas() {
        assert_eq!(parse_tags(" کار، مهم, فوری ;; کار "), vec!["کار", "مهم", "فوری"]);
        assert!(parse_tags("  ").is_empty());
    }

    #[test]
    fn badge_shows_tags_and_stars() {
        let m = Meta { tags: vec!["a".into()], rating: 3 };
        assert_eq!(m.badge(), "a  ★★★☆☆");
        assert!(Meta::default().is_empty());
    }
    #[cfg(unix)]
    #[test]
    fn roundtrip_non_utf8_path() {
        use std::os::unix::ffi::OsStringExt;
        let raw = std::ffi::OsString::from_vec(vec![b'/', b't', b'm', b'p', b'/', 0xff, b'.', b't', b'x', b't']);
        let path = PathBuf::from(raw);
        let mut map = BTreeMap::new();
        map.insert(path.clone(), Meta { tags: vec!["x".into()], rating: 1 });
        let encoded = encode(&map);
        assert_eq!(decode(&encoded), map);
    }

}