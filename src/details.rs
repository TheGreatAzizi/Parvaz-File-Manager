// SPDX-License-Identifier: GPL-3.0-or-later
//! Extra file details and small file tools: permission / owner text for the
//! optional list columns, SHA-256 checksums, symbolic links and glob matching
//! for "select by pattern".

use std::collections::HashMap;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// Unix mode bits. On Windows there are no mode bits, so synthesise a
/// reasonable rwx string from the read-only flag and the file type.
pub fn mode_of(meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        meta.permissions().mode()
    }
    #[cfg(not(unix))]
    {
        let ro = meta.permissions().readonly();
        if meta.is_dir() {
            if ro { 0o555 } else { 0o755 }
        } else if ro {
            0o444
        } else {
            0o644
        }
    }
}

/// rwxr-xr-x style permission string, with the file type as first letter.
pub fn permission_string(mode: u32, is_dir: bool, is_symlink: bool) -> String {
    let kind = if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let mut s = String::with_capacity(10);
    s.push(kind);
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        s.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        s.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        s.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    let mut chars: Vec<char> = s.chars().collect();
    if mode & 0o4000 != 0 {
        chars[3] = if mode & 0o100 != 0 { 's' } else { 'S' };
    }
    if mode & 0o2000 != 0 {
        chars[6] = if mode & 0o010 != 0 { 's' } else { 'S' };
    }
    if mode & 0o1000 != 0 {
        chars[9] = if mode & 0o001 != 0 { 't' } else { 'T' };
    }
    chars.into_iter().collect()
}

/// Permissions as text plus octal, e.g. -rw-r--r-- (644).
#[cfg(test)]
pub fn permissions_of(path: &Path) -> String {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return "—".to_string();
    };
    let mode = mode_of(&meta);
    let ft = meta.file_type();
    format!(
        "{} ({:o})",
        permission_string(mode, ft.is_dir(), ft.is_symlink()),
        mode & 0o7777
    )
}

static USER_CACHE: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);
static GROUP_CACHE: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

fn parse_id_file(path: &str) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines() {
            let cols: Vec<&str> = line.split(':').collect();
            if cols.len() >= 3 {
                if let Ok(id) = cols[2].parse::<u32>() {
                    map.entry(id).or_insert_with(|| cols[0].to_string());
                }
            }
        }
    }
    map
}

fn lookup(cache: &Mutex<Option<HashMap<u32, String>>>, file: &str, id: u32) -> String {
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(|| parse_id_file(file));
    map.get(&id).cloned().unwrap_or_else(|| id.to_string())
}

pub fn user_name(uid: u32) -> String {
    lookup(&USER_CACHE, "/etc/passwd", uid)
}

pub fn group_name(gid: u32) -> String {
    lookup(&GROUP_CACHE, "/etc/group", gid)
}

/// Permission string without the octal suffix, for the list column.
pub fn permissions_short(path: &Path) -> String {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return "—".to_string();
    };
    let ft = meta.file_type();
    permission_string(mode_of(&meta), ft.is_dir(), ft.is_symlink())
}

/// Owner and group, e.g. alice:users.
pub fn owner_of(path: &Path) -> String {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return "—".to_string();
    };
    #[cfg(unix)]
    {
        format!("{}:{}", user_name(meta.uid()), group_name(meta.gid()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        "—".to_string()
    }
}

/// SHA-256 of a file via sha256sum (coreutils). Returns the hex digest.
pub fn sha256_of(path: &Path) -> Result<String, String> {
    #[cfg(not(unix))]
    {
        // Windows has no sha256sum; certutil ships with Windows.
        let out = Command::new("certutil")
            .args(["-hashfile"])
            .arg(path)
            .arg("SHA256")
            .output()
            .map_err(|e| format!("certutil: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        return text
            .lines()
            .map(|l| l.trim().replace(' ', ""))
            .find(|l| l.len() == 64 && l.chars().all(|c| c.is_ascii_hexdigit()))
            .map(|l| l.to_lowercase())
            .ok_or_else(|| "certutil: no digest in output".to_string());
    }
    #[cfg(unix)]
    {
    let out = Command::new("sha256sum")
        .arg("--")
        .arg(path)
        .output()
        .map_err(|e| format!("sha256sum: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace()
        .next()
        .map(|s| s.to_string())
        .ok_or_else(|| "sha256sum: empty output".to_string())
    }
}

/// Name for a new symbolic link to target inside dir, avoiding clashes.
pub fn link_name(dir: &Path, target: &Path, suffix: &str) -> PathBuf {
    let base = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "link".to_string());
    let first = dir.join(format!("{base}{suffix}"));
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    for i in 2..10_000 {
        let candidate = dir.join(format!("{base}{suffix} {i}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    dir.join(format!("{base}{suffix} {}", std::process::id()))
}

fn symlink_any(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(not(unix))]
    {
        if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }
}

/// Create symbolic links in dir for every target. Returns created links.
pub fn create_links(dir: &Path, targets: &[PathBuf], suffix: &str) -> Result<Vec<PathBuf>, String> {
    let mut made: Vec<PathBuf> = Vec::new();
    for t in targets {
        let link = link_name(dir, t, suffix);
        if let Err(e) = symlink_any(t, &link) {
            // Do not leave half of the batch behind when a later link fails.
            for p in &made {
                let _ = fs::remove_file(p);
            }
            return Err(format!("{}: {e}", link.display()));
        }
        made.push(link);
    }
    Ok(made)
}

/// Case-insensitive glob match supporting * and ?. A pattern without any
/// wildcard matches names that contain it.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let pat: Vec<char> = pattern.to_lowercase().chars().collect();
    let txt: Vec<char> = name.to_lowercase().chars().collect();
    if !pat.iter().any(|c| *c == '*' || *c == '?') {
        let p: String = pat.iter().collect();
        let t: String = txt.iter().collect();
        return !p.is_empty() && t.contains(&p);
    }
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while t < txt.len() {
        if p < pat.len() && (pat[p] == '?' || pat[p] == txt[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star = Some(p);
            mark = t;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_strings() {
        assert_eq!(permission_string(0o644, false, false), "-rw-r--r--");
        assert_eq!(permission_string(0o755, true, false), "drwxr-xr-x");
        assert_eq!(permission_string(0o777, false, true), "lrwxrwxrwx");
        assert_eq!(permission_string(0o4755, false, false), "-rwsr-xr-x");
        assert_eq!(permission_string(0o1777, true, false), "drwxrwxrwt");
    }

    #[test]
    fn globs() {
        assert!(glob_match("*.txt", "Notes.TXT"));
        assert!(!glob_match("*.txt", "notes.md"));
        assert!(glob_match("img_??.png", "img_01.png"));
        assert!(!glob_match("img_??.png", "img_1.png"));
        assert!(glob_match("report", "annual-report.pdf"));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("a*b*c", "aXbYc"));
        assert!(!glob_match("a*b*c", "aXbY"));
    }

    #[test]
    fn owner_and_checksum_and_links() {
        let dir = std::env::temp_dir().join(format!("parvaz-details-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hello.txt");
        fs::write(&file, b"hello\n").unwrap();
        assert!(owner_of(&file).contains(':'));
        assert!(permissions_of(&file).starts_with('-'));
        let sum = sha256_of(&file).unwrap();
        assert_eq!(sum, "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03");
        let links = create_links(&dir, &[file.clone()], " - link").unwrap();
        assert_eq!(fs::read_link(&links[0]).unwrap(), file);
        let again = create_links(&dir, &[file.clone()], " - link").unwrap();
        assert_ne!(again[0], links[0]);
        let _ = fs::remove_dir_all(&dir);
    }
}
