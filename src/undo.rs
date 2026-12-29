// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo / redo history for file operations.
//!
//! Only operations that can be reversed without losing data are recorded:
//! copies and newly created items (undo moves them to the Trash), moves and
//! renames (undo moves them back), and moves to the Trash (undo restores
//! them). Copies or moves that replaced an existing item are not recorded,
//! because the replaced item is gone. Permanent deletion is never undoable.

use gtk::gio;
use gtk::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

const LIMIT: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoEntry {
    /// Items that were created (copied, duplicated, new folder / file,
    /// extracted folder). Undo moves them to the Trash.
    Created { paths: Vec<PathBuf> },
    /// Items that changed place: (current path, previous path).
    Moved { pairs: Vec<(PathBuf, PathBuf)> },
    /// Items moved to the Trash, by their original paths.
    Trashed { paths: Vec<PathBuf> },
}

impl UndoEntry {
    /// Short description key for the toast, e.g. "undo_copy".
    #[allow(dead_code)]
    pub fn kind(&self) -> &'static str {
        match self {
            UndoEntry::Created { .. } => "created",
            UndoEntry::Moved { .. } => "moved",
            UndoEntry::Trashed { .. } => "trashed",
        }
    }
}

/// What the caller did, captured before the operation starts.
#[derive(Clone, Debug)]
pub enum Plan {
    /// Copy: (source, destination, destination existed before).
    Copy(Vec<(PathBuf, PathBuf, bool)>),
    /// Move or rename: (source, destination, destination existed before).
    Move(Vec<(PathBuf, PathBuf, bool)>),
    Trash(Vec<PathBuf>),
    Create(PathBuf),
}

impl Plan {
    pub fn copy(pairs: &[(PathBuf, PathBuf)]) -> Plan {
        Plan::Copy(
            pairs
                .iter()
                .map(|(s, d)| (s.clone(), d.clone(), lexists(d)))
                .collect(),
        )
    }

    pub fn move_(pairs: &[(PathBuf, PathBuf)]) -> Plan {
        Plan::Move(
            pairs
                .iter()
                .map(|(s, d)| (s.clone(), d.clone(), lexists(d)))
                .collect(),
        )
    }
}

pub fn lexists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// Look at the file system after the operation and keep only the items that
/// really changed and can be reversed safely.
pub fn settle(plan: &Plan) -> Option<UndoEntry> {
    match plan {
        Plan::Copy(items) => {
            let paths: Vec<PathBuf> = items
                .iter()
                .filter(|(_, dst, existed)| !existed && lexists(dst))
                .map(|(_, dst, _)| dst.clone())
                .collect();
            (!paths.is_empty()).then_some(UndoEntry::Created { paths })
        }
        Plan::Move(items) => {
            let pairs: Vec<(PathBuf, PathBuf)> = items
                .iter()
                .filter(|(src, dst, existed)| !existed && lexists(dst) && !lexists(src))
                .map(|(src, dst, _)| (dst.clone(), src.clone()))
                .collect();
            (!pairs.is_empty()).then_some(UndoEntry::Moved { pairs })
        }
        Plan::Trash(paths) => {
            let gone: Vec<PathBuf> = paths.iter().filter(|p| !lexists(p)).cloned().collect();
            (!gone.is_empty()).then_some(UndoEntry::Trashed { paths: gone })
        }
        Plan::Create(path) => lexists(path).then(|| UndoEntry::Created {
            paths: vec![path.clone()],
        }),
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
}

impl History {
    pub fn record(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn pop_undo(&mut self) -> Option<UndoEntry> {
        self.undo.pop()
    }

    pub fn pop_redo(&mut self) -> Option<UndoEntry> {
        self.redo.pop()
    }

    pub fn push_redo(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
    }

    pub fn push_undo(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
    }
}

/// Result of applying one undo or redo step.
pub struct StepResult {
    /// The inverse entry, to put on the other stack. None if nothing worked.
    pub inverse: Option<UndoEntry>,
    /// A path to select / reveal afterwards.
    pub select: Option<PathBuf>,
    pub errors: Vec<String>,
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string_lossy().to_string())
}

fn trash_path(p: &Path) -> Result<(), String> {
    gio::File::for_path(p)
        .trash(None::<&gio::Cancellable>)
        .map_err(|e| format!("{}: {e}", name_of(p)))
}

fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn percent_decode_path(input: &str) -> PathBuf {
    let bytes = percent_decode_bytes(input);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
    }
}

fn trash_dir() -> PathBuf {
    gtk::glib::user_data_dir().join("Trash")
}

struct TrashItem {
    item: PathBuf,
    info: PathBuf,
}

#[cfg(unix)]
fn current_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata("/proc/self")
        .or_else(|_| fs::metadata(gtk::glib::home_dir()))
        .ok()
        .map(|m| m.uid())
}

/// Candidate trash directories for a file originally at `orig`: the home
/// trash plus the per-top-directory trash locations defined by the XDG trash
/// spec for files trashed on other filesystems (e.g. an external drive or a
/// separate partition).
fn trash_roots(orig: &Path) -> Vec<PathBuf> {
    let home = trash_dir();
    let mut roots = vec![home.clone()];
    if let Some(parent) = orig.parent() {
        #[cfg(unix)]
        if let Some(uid) = current_uid() {
            for anc in parent.ancestors() {
                let direct = anc.join(format!(".Trash-{uid}"));
                let shared = anc.join(".Trash").join(uid.to_string());
                for dir in [direct, shared] {
                    if dir != home && !roots.contains(&dir) && dir.is_dir() {
                        roots.push(dir);
                    }
                }
            }
        }
    }
    roots
}

/// Find the newest trash entry whose original path is `orig`.
/// Reads the XDG trash info files directly, so it also works when the
/// `trash:///` GVfs backend is not available.
fn find_in_trash(orig: &Path) -> Option<TrashItem> {
    let mut best: Option<(String, TrashItem)> = None;
    for root in trash_roots(orig) {
        let info_dir = root.join("info");
        let files_dir = root.join("files");
        let Ok(rd) = fs::read_dir(&info_dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let info_path = entry.path();
            let Some(fname) = info_path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            let Some(item_name) = fname.strip_suffix(".trashinfo") else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&info_path) else {
                continue;
            };
            let mut path_line = None;
            let mut date = String::new();
            for line in text.lines() {
                if let Some(v) = line.strip_prefix("Path=") {
                    path_line = Some(percent_decode_path(v.trim()));
                } else if let Some(v) = line.strip_prefix("DeletionDate=") {
                    date = v.trim().to_string();
                }
            }
            let Some(p) = path_line else { continue };
            if p != orig {
                continue;
            }
            let item = files_dir.join(item_name);
            if !lexists(&item) {
                continue;
            }
            if best.as_ref().map(|(d, _)| date >= *d).unwrap_or(true) {
                best = Some((date, TrashItem { item, info: info_path }));
            }
        }
    }
    best.map(|(_, item)| item)
}

fn restore_from_trash(orig: &Path) -> Result<(), String> {
    if lexists(orig) {
        return Err(format!("{}: {}", name_of(orig), crate::i18n::tr("name_exists")));
    }
    let Some(found) = find_in_trash(orig) else {
        return Err(format!(
            "{}: {}",
            name_of(orig),
            crate::i18n::tr("undo_not_in_trash")
        ));
    };
    if let Some(parent) = orig.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let moved = if fs::rename(&found.item, orig).is_ok() {
        Ok(())
    } else {
        // Different file systems: copy, then remove.
        match std::process::Command::new("cp").arg("-a").arg("--").arg(&found.item).arg(orig).status() {
            Ok(st) if st.success() => crate::fileops::remove_any(&found.item).map_err(|e| e.to_string()),
            Ok(st) => Err(format!("cp failed ({st})")),
            Err(e) => Err(e.to_string()),
        }
    };
    match moved {
        Ok(()) => {
            let _ = fs::remove_file(&found.info);
            Ok(())
        }
        Err(e) => Err(format!("{}: {e}", name_of(orig))),
    }
}

/// Move `from` back to `to` without replacing anything.
fn move_back(from: &Path, to: &Path) -> Result<(), String> {
    if !lexists(from) {
        return Err(format!("{}: {}", name_of(from), crate::i18n::tr("undo_missing")));
    }
    if lexists(to) {
        return Err(format!("{}: {}", name_of(to), crate::i18n::tr("name_exists")));
    }
    if let Some(parent) = to.parent() {
        if !parent.exists() {
            return Err(format!("{}: {}", name_of(to), crate::i18n::tr("undo_missing")));
        }
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Different file systems: copy, then remove the source.
    let status = std::process::Command::new("cp")
        .arg("-a")
        .arg("--")
        .arg(from)
        .arg(to)
        .status();
    match status {
        Ok(s) if s.success() => fileops_remove(from).map_err(|e| format!("{}: {e}", name_of(from))),
        Ok(s) => Err(format!("{}: cp failed ({s})", name_of(from))),
        Err(e) => Err(format!("{}: {e}", name_of(from))),
    }
}

fn fileops_remove(p: &Path) -> std::io::Result<()> {
    crate::fileops::remove_any(p)
}

/// Reverse `entry`. `undoing` is true for undo, false for redo.
pub fn apply(entry: &UndoEntry, undoing: bool) -> StepResult {
    let mut errors = Vec::new();
    let mut select = None;
    let inverse = match (entry, undoing) {
        // Undo a creation: move the created items to the Trash.
        (UndoEntry::Created { paths }, true) => {
            let mut done = Vec::new();
            for p in paths {
                if !lexists(p) {
                    errors.push(format!("{}: {}", name_of(p), crate::i18n::tr("undo_missing")));
                    continue;
                }
                match trash_path(p) {
                    Ok(()) => done.push(p.clone()),
                    Err(e) => errors.push(e),
                }
            }
            (!done.is_empty()).then_some(UndoEntry::Created { paths: done })
        }
        // Redo a creation: bring the items back from the Trash.
        (UndoEntry::Created { paths }, false) => {
            let mut done = Vec::new();
            for p in paths {
                match restore_from_trash(p) {
                    Ok(()) => {
                        if select.is_none() {
                            select = Some(p.clone());
                        }
                        done.push(p.clone());
                    }
                    Err(e) => errors.push(e),
                }
            }
            (!done.is_empty()).then_some(UndoEntry::Created { paths: done })
        }
        // Undo a move: current -> previous. Redo a move: previous -> current.
        (UndoEntry::Moved { pairs }, _) => {
            let mut done = Vec::new();
            for (cur, prev) in pairs {
                let (from, to) = if undoing { (cur, prev) } else { (prev, cur) };
                match move_back(from, to) {
                    Ok(()) => {
                        if select.is_none() {
                            select = Some(to.clone());
                        }
                        done.push((cur.clone(), prev.clone()));
                    }
                    Err(e) => errors.push(e),
                }
            }
            (!done.is_empty()).then_some(UndoEntry::Moved { pairs: done })
        }
        // Undo a trash: restore. Redo: trash again.
        (UndoEntry::Trashed { paths }, true) => {
            let mut done = Vec::new();
            for p in paths {
                match restore_from_trash(p) {
                    Ok(()) => {
                        if select.is_none() {
                            select = Some(p.clone());
                        }
                        done.push(p.clone());
                    }
                    Err(e) => errors.push(e),
                }
            }
            (!done.is_empty()).then_some(UndoEntry::Trashed { paths: done })
        }
        (UndoEntry::Trashed { paths }, false) => {
            let mut done = Vec::new();
            for p in paths {
                if !lexists(p) {
                    errors.push(format!("{}: {}", name_of(p), crate::i18n::tr("undo_missing")));
                    continue;
                }
                match trash_path(p) {
                    Ok(()) => done.push(p.clone()),
                    Err(e) => errors.push(e),
                }
            }
            (!done.is_empty()).then_some(UndoEntry::Trashed { paths: done })
        }
    };
    StepResult {
        inverse,
        select,
        errors,
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        // /tmp cannot be trashed by GLib ("system internal mounts"), so keep
        // test files under the home directory.
        let base = gtk::glib::home_dir().join(".cache");
        let _ = fs::create_dir_all(&base);
        let dir = base.join(format!(
            "parvaz-undo-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copy_plan_records_only_new_destinations() {
        let dir = tmp("copy");
        let src = dir.join("a.txt");
        fs::write(&src, b"a").unwrap();
        let dst = dir.join("b.txt");
        let replaced = dir.join("c.txt");
        fs::write(&replaced, b"old").unwrap();
        let plan = Plan::copy(&[
            (src.clone(), dst.clone()),
            (src.clone(), replaced.clone()),
        ]);
        fs::write(&dst, b"a").unwrap();
        fs::write(&replaced, b"a").unwrap();
        assert_eq!(
            settle(&plan),
            Some(UndoEntry::Created { paths: vec![dst] })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_plan_requires_source_gone_and_free_destination() {
        let dir = tmp("move");
        let src = dir.join("a.txt");
        fs::write(&src, b"a").unwrap();
        let dst = dir.join("sub-a.txt");
        let plan = Plan::move_(&[(src.clone(), dst.clone())]);
        fs::rename(&src, &dst).unwrap();
        assert_eq!(
            settle(&plan),
            Some(UndoEntry::Moved {
                pairs: vec![(dst.clone(), src.clone())]
            })
        );
        // Undo moves it back.
        let res = apply(settle(&plan).as_ref().unwrap(), true);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert!(src.exists() && !dst.exists());
        // Redo moves it again.
        let res = apply(res.inverse.as_ref().unwrap(), false);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert!(dst.exists() && !src.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_move_never_replaces_an_existing_file() {
        let dir = tmp("noreplace");
        let prev = dir.join("a.txt");
        let cur = dir.join("b.txt");
        fs::write(&prev, b"other").unwrap();
        fs::write(&cur, b"moved").unwrap();
        let entry = UndoEntry::Moved {
            pairs: vec![(cur.clone(), prev.clone())],
        };
        let res = apply(&entry, true);
        assert!(res.inverse.is_none());
        assert_eq!(res.errors.len(), 1);
        assert_eq!(fs::read(&prev).unwrap(), b"other");
        assert_eq!(fs::read(&cur).unwrap(), b"moved");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_clears_redo_on_new_record() {
        let mut h = History::default();
        assert!(!h.can_undo());
        h.record(UndoEntry::Created {
            paths: vec![PathBuf::from("/x")],
        });
        let e = h.pop_undo().unwrap();
        h.push_redo(e);
        assert!(h.can_redo());
        h.record(UndoEntry::Trashed {
            paths: vec![PathBuf::from("/y")],
        });
        assert!(!h.can_redo());
        assert!(h.can_undo());
    }

    #[test]
    fn trash_and_restore_round_trip() {
        let dir = tmp("trash");
        let f = dir.join("gone.txt");
        fs::write(&f, b"x").unwrap();
        let plan = Plan::Trash(vec![f.clone()]);
        gio::File::for_path(&f)
            .trash(None::<&gio::Cancellable>)
            .expect("trash should work in the test environment");
        let entry = settle(&plan).expect("trashed item recorded");
        let res = apply(&entry, true);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert_eq!(fs::read(&f).unwrap(), b"x");
        // Redo puts it back in the Trash.
        let res = apply(res.inverse.as_ref().unwrap(), false);
        assert!(res.errors.is_empty(), "{:?}", res.errors);
        assert!(!f.exists());
        // Clean up the trash entry.
        if let Some(item) = find_in_trash(&f) {
            let _ = crate::fileops::remove_any(&item.item);
            let _ = fs::remove_file(&item.info);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn restore_finds_topdir_trash_entry() {
        let dir = tmp("topdir");
        let uid = current_uid().expect("uid");
        let root = dir.join(format!(".Trash-{uid}"));
        fs::create_dir_all(root.join("info")).unwrap();
        fs::create_dir_all(root.join("files")).unwrap();
        let orig = dir.join("work").join("report.txt");
        fs::create_dir_all(orig.parent().unwrap()).unwrap();
        let item = root.join("files").join("report.txt");
        fs::write(&item, b"report").unwrap();
        let info = root.join("info").join("report.txt.trashinfo");
        fs::write(
            &info,
            format!(
                "[Trash Info]\nPath={}\nDeletionDate=2026-01-01T00:00:00\n",
                orig.to_string_lossy()
            ),
        )
        .unwrap();
        restore_from_trash(&orig).expect("restore from topdir trash");
        assert_eq!(fs::read(&orig).unwrap(), b"report");
        assert!(!item.exists());
        assert!(!info.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
