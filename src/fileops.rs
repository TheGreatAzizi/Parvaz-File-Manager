// SPDX-License-Identifier: GPL-3.0-or-later
//! File operations (copy, move, trash, delete, restore) with a background
//! worker and a small modal progress window.

use crate::i18n;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum Job {
    /// (source, destination) pairs computed by the caller.
    Copy { pairs: Vec<(PathBuf, PathBuf)> },
    Move { pairs: Vec<(PathBuf, PathBuf)> },
    Trash { paths: Vec<PathBuf> },
    Delete { paths: Vec<PathBuf> },
    DeleteTrash { uris: Vec<String> },
    /// (trash URI, destination path) pairs.
    Restore { items: Vec<(String, PathBuf)> },
    /// (old, new) pairs; renames within the same folder.
    Rename { pairs: Vec<(PathBuf, PathBuf)> },
    EmptyTrash,
    /// Create a ZIP archive at `dest` from `sources`.
    CompressZip { sources: Vec<PathBuf>, dest: PathBuf },
    /// Extract an archive into the new folder `dest`.
    Extract {
        archive: PathBuf,
        dest: PathBuf,
        kind: crate::archive::ArchiveKind,
    },
}

#[derive(Debug)]
pub struct OpOutcome {
    pub cancelled: bool,
    pub summary: String,
    pub error: Option<String>,
}

enum Poke {
    Progress { done: u64, total: u64, label: String },
    Done(OpOutcome),
}

#[derive(Debug)]
enum Fail {
    Cancelled,
    Msg(String),
}

impl Fail {
    #[cfg(test)]
    fn msg(self) -> String {
        match self {
            Fail::Cancelled => String::new(),
            Fail::Msg(m) => m,
        }
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), Fail> {
    if cancel.load(AtomicOrdering::Relaxed) {
        Err(Fail::Cancelled)
    } else {
        Ok(())
    }
}

fn io_fail(e: impl std::fmt::Display) -> Fail {
    Fail::Msg(e.to_string())
}

fn exists_no_follow(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Preserve Unix permission bits when copying. Windows has no mode bits.
fn copy_mode(meta: &fs::Metadata, dst: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (meta, dst);
    }
}

fn symlink_any(target: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, dst)
    }
    #[cfg(not(unix))]
    {
        if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, dst)
        } else {
            std::os::windows::fs::symlink_file(target, dst)
        }
    }
}

/// Remove a file, symlink or whole directory tree.
pub fn remove_any(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn unique_restore_target(target: &Path) -> PathBuf {
    if !target.exists() {
        return target.to_path_buf();
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("/"));
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "restored".to_string());
    let is_dir = target.is_dir();
    parent.join(crate::model::unique_restore_name(parent, &name, is_dir))
}

/// Recursively copy `src` to `dst`, merging into existing directories and
/// replacing existing files. Symlinks are copied as symlinks.
fn copy_recursive(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), Fail> {
    check_cancel(cancel)?;
    let meta = fs::symlink_metadata(src).map_err(io_fail)?;
    let ftype = meta.file_type();

    if ftype.is_symlink() {
        let target = fs::read_link(src).map_err(io_fail)?;
        if let Ok(dm) = fs::symlink_metadata(dst) {
            if dm.file_type().is_dir() {
                fs::remove_dir_all(dst).map_err(io_fail)?;
            } else {
                fs::remove_file(dst).map_err(io_fail)?;
            }
        }
        symlink_any(&target, dst).map_err(io_fail)?;
        return Ok(());
    }

    if ftype.is_dir() {
        if let Ok(dm) = fs::symlink_metadata(dst) {
            if !dm.file_type().is_dir() {
                fs::remove_file(dst).map_err(io_fail)?;
            }
        }
        fs::create_dir_all(dst).map_err(io_fail)?;
        let rd = fs::read_dir(src).map_err(io_fail)?;
        for entry in rd {
            check_cancel(cancel)?;
            let entry = entry.map_err(io_fail)?;
            let child_dst = dst.join(entry.file_name());
            copy_recursive(&entry.path(), &child_dst, cancel, on_bytes)?;
        }
        copy_mode(&meta, dst);
        return Ok(());
    }

    if !ftype.is_file() {
        // Sockets, FIFOs, device nodes: skip silently.
        return Ok(());
    }

    if let Ok(dm) = fs::symlink_metadata(dst) {
        if dm.file_type().is_dir() {
            fs::remove_dir_all(dst).map_err(io_fail)?;
        }
    }
    let _ = check_cancel(cancel);
    let mut reader = fs::File::open(src).map_err(io_fail)?;
    let mut writer = fs::File::create(dst).map_err(io_fail)?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(AtomicOrdering::Relaxed) {
            drop(writer);
            let _ = fs::remove_file(dst);
            return Err(Fail::Cancelled);
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                drop(writer);
                let _ = fs::remove_file(dst);
                return Err(io_fail(e));
            }
        };
        if let Err(e) = writer.write_all(&buf[..n]) {
            drop(writer);
            let _ = fs::remove_file(dst);
            return Err(io_fail(e));
        }
        on_bytes(n as u64);
    }
    drop(writer);
    copy_mode(&meta, dst);
    Ok(())
}

/// Recursively sum the sizes of regular files (without following symlinks).
fn compute_total(src: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(src) else {
        return 0;
    };
    let ft = meta.file_type();
    if ft.is_file() {
        return meta.len();
    }
    if ft.is_dir() {
        let mut sum = 0u64;
        if let Ok(rd) = fs::read_dir(src) {
            for entry in rd.flatten() {
                sum = sum.saturating_add(compute_total(&entry.path()));
            }
        }
        return sum;
    }
    0
}

/// Canonical path of `path` without following a symlink in its final
/// component, so a moved symlink is compared as the link itself rather than
/// its target.
fn canonical_entry(path: &Path) -> Option<PathBuf> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path.file_name()?;
    fs::canonicalize(parent).ok().map(|p| p.join(name))
}

/// Resolve `path` to a canonical absolute path even when its final component
/// (or a trailing chain of components) does not exist yet. Symbolic links in
/// the existing prefix are resolved, so copy/move self-containment checks
/// cannot be bypassed through a symlinked destination folder.
fn canonicalize_allow_missing(path: &Path) -> Option<PathBuf> {
    if let Ok(canon) = fs::canonicalize(path) {
        return Some(canon);
    }
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = path;
    loop {
        let name = cur.file_name()?;
        tail.push(name.to_os_string());
        cur = cur.parent()?;
        let base = if cur.as_os_str().is_empty() {
            fs::canonicalize(".").ok()
        } else {
            fs::canonicalize(cur).ok()
        };
        if let Some(mut out) = base {
            for comp in tail.iter().rev() {
                out.push(comp);
            }
            return Some(out);
        }
    }
}

/// Refuse to copy an item onto itself or a real directory into its own
/// subtree. Without this, copying /a through a symlink into /a/sub would
/// recurse forever until the disk or path limit is hit.
fn validate_copy_destination(src: &Path, dst: &Path) -> Result<(), Fail> {
    let meta = fs::symlink_metadata(src).map_err(io_fail)?;
    let src_is_dir = meta.file_type().is_dir();
    let src_entry = canonical_entry(src).or_else(|| canonicalize_allow_missing(src));
    let dst_canon = canonicalize_allow_missing(dst);
    if let (Some(src_entry), Some(dst_canon)) = (src_entry.as_ref(), dst_canon.as_ref()) {
        if src_entry == dst_canon {
            return Err(Fail::Msg(if src_is_dir {
                crate::i18n::tr("copy_into_self").to_string()
            } else {
                crate::i18n::tr("name_exists").to_string()
            }));
        }
    }
    if src_is_dir {
        if let (Ok(canon_src), Some(canon_dst)) = (fs::canonicalize(src), dst_canon) {
            if canon_dst.starts_with(&canon_src) {
                return Err(Fail::Msg(crate::i18n::tr("copy_into_self").to_string()));
            }
        }
    }
    Ok(())
}

fn copy_item(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), Fail> {
    check_cancel(cancel)?;
    validate_copy_destination(src, dst)?;
    copy_recursive(src, dst, cancel, on_bytes)
}

fn move_item(
    src: &Path,
    dst: &Path,
    overwrite: bool,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), Fail> {
    check_cancel(cancel)?;
    if src == dst {
        return Ok(());
    }

    let src_meta = fs::symlink_metadata(src).map_err(io_fail)?;
    let src_is_dir = src_meta.file_type().is_dir();

    // Validate before removing anything at the destination. Otherwise an
    // invalid move such as /a -> /a/b would already have deleted /a/b.
    if src_is_dir {
        // Refuse to move a directory inside itself.
        let dst_parent = dst
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if let (Ok(canon_src), Ok(canon_parent)) =
            (fs::canonicalize(src), fs::canonicalize(dst_parent))
        {
            if canon_parent.starts_with(&canon_src) {
                return Err(Fail::Msg(crate::i18n::tr("copy_into_self").to_string()));
            }
        }
    }

    if overwrite && exists_no_follow(dst) {
        // If the existing destination is a real directory containing the
        // source, removing it would delete the source too. Refuse first.
        if let Ok(dst_meta) = fs::symlink_metadata(dst) {
            if dst_meta.file_type().is_dir() {
                if let (Some(canon_src), Ok(canon_dst)) =
                    (canonical_entry(src), fs::canonicalize(dst))
                {
                    if canon_src.starts_with(&canon_dst) {
                        return Err(Fail::Msg(crate::i18n::tr("move_onto_ancestor").to_string()));
                    }
                }
            }
        }
        remove_any(dst).map_err(io_fail)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(18) => {
            // EXDEV: different filesystem — copy then remove source.
            let _ = on_bytes;
            copy_recursive(src, dst, cancel, on_bytes)?;
            remove_any(src).map_err(io_fail)?;
            Ok(())
        }
        Err(e) => Err(io_fail(e)),
    }
}

fn outcome_for(name: &str, ok_count: usize, errors: Vec<String>) -> OpOutcome {
    let summary = match name {
        "copy" => i18n::copied(ok_count),
        "move" => i18n::moved(ok_count),
        "trash" => i18n::trashed(ok_count),
        "delete" => i18n::deleted(ok_count),
        "restore" => i18n::restored(ok_count),
        "rename" => i18n::renamed(ok_count),
        "compress" => {
            if ok_count > 0 {
                i18n::tr("archive_created").to_string()
            } else {
                String::new()
            }
        }
        "extract" => {
            if ok_count > 0 {
                i18n::tr("archive_extracted").to_string()
            } else {
                String::new()
            }
        }
        "empty" => i18n::empty_trash_done(),
        _ => String::new(),
    };
    let error = if errors.is_empty() {
        None
    } else {
        Some(errors.join("\n"))
    };
    OpOutcome {
        cancelled: false,
        summary,
        error,
    }
}

fn cancelled_outcome() -> OpOutcome {
    OpOutcome {
        cancelled: true,
        summary: i18n::op_cancelled(),
        error: None,
    }
}

fn emit(tx: &mpsc::Sender<Poke>, done: u64, total: u64, label: &str) {
    let _ = tx.send(Poke::Progress {
        done,
        total,
        label: label.to_string(),
    });
}

fn execute(job: &Job, tx: &mpsc::Sender<Poke>, cancel: &AtomicBool) -> OpOutcome {
    let mut errors: Vec<String> = Vec::new();
    let mut ok_count = 0usize;

    match job {
        Job::Copy { pairs } => {
            let total: u64 = pairs.iter().map(|(s, _)| compute_total(s)).sum();
            let mut done = 0u64;
            for (src, dst) in pairs {
                let label = src
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                emit(tx, done, total, &label);
                let mut cb = |delta: u64| {
                    done = done.saturating_add(delta);
                    emit(tx, done.min(total), total, &label);
                };
                match copy_item(src, dst, cancel, &mut cb) {
                    Ok(()) => {
                        ok_count += 1;
                        // Account for empty files / dirs with zero bytes.
                        let item_total = compute_total(src);
                        done = done.max(done);
                        let _ = item_total;
                    }
                    Err(Fail::Cancelled) => return cancelled_outcome(),
                    Err(Fail::Msg(m)) => {
                        let name = src
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        errors.push(format!("{name}: {m}"));
                    }
                }
            }
            outcome_for("copy", ok_count, errors)
        }
        Job::Move { pairs } => {
            let sizes: Vec<u64> = pairs.iter().map(|(s, _)| compute_total(s)).collect();
            let total: u64 = sizes.iter().sum();
            let mut base_done = 0u64;
            for ((src, dst), size) in pairs.iter().zip(sizes.iter()) {
                let label = src
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                emit(tx, base_done, total, &label);
                let mut partial = 0u64;
                let mut cb = |delta: u64| {
                    partial = partial.saturating_add(delta);
                    emit(tx, (base_done + partial).min(total), total, &label);
                };
                // An existing destination means the caller already confirmed
                // replacement; moves always replace when a target exists.
                match move_item(src, dst, true, cancel, &mut cb) {
                    Ok(()) => {
                        ok_count += 1;
                        base_done = base_done.saturating_add(*size);
                        emit(tx, base_done.min(total), total, &label);
                    }
                    Err(Fail::Cancelled) => return cancelled_outcome(),
                    Err(Fail::Msg(m)) => {
                        let name = src
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        errors.push(format!("{name}: {m}"));
                        base_done = base_done.saturating_add(*size);
                    }
                }
            }
            outcome_for("move", ok_count, errors)
        }
        Job::Rename { pairs } => {
            let total = pairs.len() as u64;
            let mut done = 0u64;
            for (src, dst) in pairs {
                if cancel.load(AtomicOrdering::Relaxed) {
                    return cancelled_outcome();
                }
                let label = src
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                emit(tx, done, total, &label);
                // The caller has already checked that no destination exists.
                let mut cb = |_: u64| {};
                match move_item(src, dst, false, cancel, &mut cb) {
                    Ok(()) => ok_count += 1,
                    Err(Fail::Cancelled) => return cancelled_outcome(),
                    Err(Fail::Msg(m)) => errors.push(format!("{label}: {m}")),
                }
                done += 1;
                emit(tx, done, total, &label);
            }
            outcome_for("rename", ok_count, errors)
        }
        Job::Trash { paths } => {
            let total = paths.len() as u64;
            for (i, path) in paths.iter().enumerate() {
                if cancel.load(AtomicOrdering::Relaxed) {
                    return cancelled_outcome();
                }
                let label = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                emit(tx, i as u64, total, &label);
                let file = gio::File::for_path(path);
                match file.trash(None::<&gio::Cancellable>) {
                    Ok(()) => ok_count += 1,
                    Err(e) => errors.push(format!("{label}: {e}")),
                }
            }
            emit(tx, total, total, "");
            outcome_for("trash", ok_count, errors)
        }
        Job::Delete { paths } => {
            let total = paths.len() as u64;
            for (i, path) in paths.iter().enumerate() {
                if cancel.load(AtomicOrdering::Relaxed) {
                    return cancelled_outcome();
                }
                let label = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                emit(tx, i as u64, total, &label);
                match remove_any(path) {
                    Ok(()) => ok_count += 1,
                    Err(e) => errors.push(format!("{label}: {e}")),
                }
            }
            emit(tx, total, total, "");
            outcome_for("delete", ok_count, errors)
        }
        Job::DeleteTrash { uris } => {
            let total = uris.len() as u64;
            for (i, uri) in uris.iter().enumerate() {
                if cancel.load(AtomicOrdering::Relaxed) {
                    return cancelled_outcome();
                }
                emit(tx, i as u64, total, "");
                let file = gio::File::for_uri(uri);
                match file.delete(None::<&gio::Cancellable>) {
                    Ok(()) => ok_count += 1,
                    Err(e) => errors.push(e.to_string()),
                }
            }
            emit(tx, total, total, "");
            outcome_for("delete", ok_count, errors)
        }
        Job::Restore { items } => {
            let total = items.len() as u64;
            for (i, (uri, target)) in items.iter().enumerate() {
                if cancel.load(AtomicOrdering::Relaxed) {
                    return cancelled_outcome();
                }
                let target = unique_restore_target(target);
                let label = target
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                emit(tx, i as u64, total, &label);
                let file = gio::File::for_uri(uri);
                let dest = gio::File::for_path(&target);
                match file.move_(&dest, gio::FileCopyFlags::NONE, None::<&gio::Cancellable>, None) {
                    Ok(()) => ok_count += 1,
                    Err(e) => errors.push(format!("{label}: {e}")),
                }
            }
            emit(tx, total, total, "");
            outcome_for("restore", ok_count, errors)
        }
        Job::CompressZip { sources, dest } => {
            let label = dest
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            emit(tx, 0, 0, &label);
            match crate::archive::create_zip(dest, sources) {
                Ok(()) => outcome_for("compress", 1, errors),
                Err(m) => outcome_for("compress", 0, vec![m]),
            }
        }
        Job::Extract { archive, dest, kind } => {
            let label = archive
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            emit(tx, 0, 0, &label);
            match crate::archive::extract(archive, dest, *kind) {
                Ok(()) => outcome_for("extract", 1, errors),
                Err(m) => outcome_for("extract", 0, vec![m]),
            }
        }
        Job::EmptyTrash => {
            let trash = gio::File::for_uri("trash:///");
            let attrs = "standard::name,standard::display-name,standard::type";
            let enumerator = match trash.enumerate_children(
                attrs,
                gio::FileQueryInfoFlags::NONE,
                None::<&gio::Cancellable>,
            ) {
                Ok(e) => e,
                Err(e) => return outcome_for("empty", 0, vec![e.to_string()]),
            };
            let mut done = 0u64;
            loop {
                if cancel.load(AtomicOrdering::Relaxed) {
                    return cancelled_outcome();
                }
                match enumerator.next_file(None::<&gio::Cancellable>) {
                    Ok(Some(info)) => {
                        let child = enumerator.child(&info);
                        let label = info.display_name().to_string();
                        emit(tx, done, 0, &label);
                        match child.delete(None::<&gio::Cancellable>) {
                            Ok(()) => {
                                ok_count += 1;
                                done += 1;
                            }
                            Err(e) => errors.push(format!("{label}: {e}")),
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        errors.push(e.to_string());
                        break;
                    }
                }
            }
            emit(tx, done, done, "");
            outcome_for("empty", ok_count, errors)
        }
    }
}

/// Run `job` on a worker thread and show a modal progress dialog (with cancel)
/// until it finishes. `on_finish` is called on the GTK main thread.
pub fn start_operation<F>(parent: &impl IsA<gtk::Window>, title: &str, job: Job, on_finish: F)
where
    F: Fn(OpOutcome) + 'static,
{
    let dialog = gtk::Window::builder()
        .title(title)
        .transient_for(parent.as_ref())
        .modal(true)
        .resizable(false)
        .default_width(440)
        .build();
    dialog.add_css_class("parvaz-progress-window");

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 12);
    vbox.set_margin_top(20);
    vbox.set_margin_bottom(18);
    vbox.set_margin_start(20);
    vbox.set_margin_end(20);

    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    label.set_max_width_chars(48);
    label.add_css_class("parvaz-progress-label");

    let bar = gtk::ProgressBar::new();
    bar.set_show_text(false);
    bar.set_hexpand(true);

    let cancel_btn = gtk::Button::with_label(i18n::tr("cancel"));
    cancel_btn.set_halign(gtk::Align::End);

    vbox.append(&label);
    vbox.append(&bar);
    vbox.append(&cancel_btn);
    dialog.set_child(Some(&vbox));

    let cancel = Arc::new(AtomicBool::new(false));

    let cancel_clicked = cancel.clone();
    let label_clone = label.clone();
    let cancel_btn_clone = cancel_btn.clone();
    cancel_btn.connect_clicked(move |_| {
        cancel_clicked.store(true, AtomicOrdering::Relaxed);
        cancel_btn_clone.set_sensitive(false);
        label_clone.set_label(&i18n::op_cancelled());
    });

    let job_finished = Rc::new(std::cell::Cell::new(false));
    let finished_close = job_finished.clone();
    let cancel_close = cancel.clone();
    let label_close = label.clone();
    let cancel_btn_close = cancel_btn.clone();
    dialog.connect_close_request(move |_| {
        if finished_close.get() {
            // Programmatic close after the job finished.
            return glib::Propagation::Proceed;
        }
        // User tried to close the progress window: request cancellation and
        // keep the window up until the worker acknowledges it.
        cancel_close.store(true, AtomicOrdering::Relaxed);
        label_close.set_label(&i18n::op_cancelled());
        cancel_btn_close.set_sensitive(false);
        glib::Propagation::Stop
    });

    let (tx, rx) = mpsc::channel::<Poke>();
    let worker_tx = tx.clone();
    let worker_cancel = cancel.clone();
    std::thread::spawn(move || {
        let outcome = execute(&job, &worker_tx, &worker_cancel);
        let _ = worker_tx.send(Poke::Done(outcome));
    });

    let on_finish = Rc::new(std::cell::RefCell::new(Some(on_finish)));
    let bar_clone = bar.clone();
    let label_poll = label.clone();
    let dialog_clone = dialog.clone();
    let job_finished_poll = job_finished.clone();

    glib::timeout_add_local(Duration::from_millis(60), move || {
        let mut finished: Option<OpOutcome> = None;
        while let Ok(poke) = rx.try_recv() {
            match poke {
                Poke::Progress { done, total, label } => {
                    if !label.is_empty() {
                        label_poll.set_label(&label);
                        label_poll.set_tooltip_text(Some(&label));
                    }
                    if total > 0 {
                        bar_clone.set_fraction((done as f64 / total as f64).clamp(0.0, 1.0));
                    } else {
                        bar_clone.pulse();
                    }
                }
                Poke::Done(outcome) => {
                    finished = Some(outcome);
                }
            }
        }
        if let Some(outcome) = finished {
            job_finished_poll.set(true);
            dialog_clone.close();
            if let Some(cb) = on_finish.borrow_mut().take() {
                cb(outcome);
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });

    // Only present the progress window if the job takes noticeable time, so
    // quick copies don't flash a modal dialog and steal focus.
    let dialog_delayed = dialog.clone();
    let finished_present = job_finished.clone();
    glib::timeout_add_local_once(Duration::from_millis(200), move || {
        if !finished_present.get() {
            dialog_delayed.present();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "parvaz-fileops-{}-{}-{}",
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
    fn moving_folder_into_itself_keeps_existing_descendant() {
        let dir = tmp("into-self");
        let src = dir.join("a");
        let dst = src.join("b");
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("keep.txt"), b"keep").unwrap();
        let cancel = AtomicBool::new(false);
        let mut cb = |_: u64| {};
        let err = move_item(&src, &dst, true, &cancel, &mut cb).unwrap_err();
        assert!(!err.msg().is_empty());
        assert!(src.is_dir());
        assert_eq!(fs::read(dst.join("keep.txt")).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn moving_into_existing_ancestor_does_not_delete_source() {
        let dir = tmp("onto-ancestor");
        let parent = dir.join("a");
        let src = parent.join("b");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("keep.txt"), b"keep").unwrap();
        let cancel = AtomicBool::new(false);
        let mut cb = |_: u64| {};
        let err = move_item(&src, &parent, true, &cancel, &mut cb).unwrap_err();
        assert!(!err.msg().is_empty());
        assert_eq!(fs::read(src.join("keep.txt")).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_replaces_existing_file() {
        let dir = tmp("overwrite");
        let src = dir.join("new.txt");
        let dst = dir.join("old.txt");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        let cancel = AtomicBool::new(false);
        let mut cb = |_: u64| {};
        move_item(&src, &dst, true, &cancel, &mut cb).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn moving_symlink_into_target_directory_works() {
        let dir = tmp("symlink");
        let target = dir.join("target");
        fs::create_dir_all(&target).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let dst = target.join("link");
        let cancel = AtomicBool::new(false);
        let mut cb = |_: u64| {};
        move_item(&link, &dst, false, &cancel, &mut cb).unwrap();
        assert!(!link.exists());
        assert!(fs::symlink_metadata(&dst).unwrap().file_type().is_symlink());
        let _ = fs::remove_dir_all(&dir);
    }
    #[cfg(unix)]
    #[test]
    fn copy_refuses_folder_into_itself_through_symlink() {
        let dir = tmp("copy-self");
        let src = dir.join("folder");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("keep.txt"), b"keep").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&src, &link).unwrap();
        let dst = link.join("copy");
        let cancel = AtomicBool::new(false);
        let mut cb = |_: u64| {};
        let err = copy_item(&src, &dst, &cancel, &mut cb).unwrap_err();
        assert!(!err.msg().is_empty());
        assert!(!src.join("copy").exists());
        assert_eq!(fs::read(src.join("keep.txt")).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_refuses_file_onto_itself() {
        let dir = tmp("copy-same-file");
        let file = dir.join("same.txt");
        fs::write(&file, b"data").unwrap();
        let cancel = AtomicBool::new(false);
        let mut cb = |_: u64| {};
        let err = copy_item(&file, &file, &cancel, &mut cb).unwrap_err();
        assert!(!err.msg().is_empty());
        assert_eq!(fs::read(&file).unwrap(), b"data");
        let _ = fs::remove_dir_all(&dir);
    }

}