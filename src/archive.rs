// SPDX-License-Identifier: GPL-3.0-or-later
//! Archive helpers: recognise archives, choose names, and build / extract
//! ZIP and TAR archives through Python's standard library (zipfile, tarfile),
//! which refuses unsafe member paths.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Tar,
}

/// Recognise an archive by file name.
pub fn kind_of(name: &str) -> Option<ArchiveKind> {
    let lower = name.to_lowercase();
    if lower.ends_with(".zip") {
        return Some(ArchiveKind::Zip);
    }
    const TAR: [&str; 8] = [
        ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz", ".tbz2", ".tar.xz", ".txz",
    ];
    if TAR.iter().any(|ext| lower.ends_with(ext)) {
        return Some(ArchiveKind::Tar);
    }
    None
}

/// Name of the folder an archive is extracted into: the archive name without
/// its extension.
pub fn extract_folder_name(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [
        ".tar.gz", ".tar.bz2", ".tar.xz", ".tgz", ".tbz2", ".tbz", ".txz", ".tar", ".zip",
    ] {
        if lower.ends_with(ext) && lower.len() > ext.len() {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    format!("{name}-extracted")
}

/// Suggested archive name for a selection.
pub fn suggested_zip_name(names: &[String], folder_name: &str, default_name: &str) -> String {
    if names.len() == 1 {
        format!("{}.zip", names[0])
    } else if !folder_name.is_empty() {
        format!("{folder_name}.zip")
    } else {
        format!("{default_name}.zip")
    }
}

fn python() -> Result<PathBuf, String> {
    for candidate in ["python3", "python"] {
        if Command::new(candidate)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Ok(PathBuf::from(candidate));
        }
    }
    Err(crate::i18n::tr("archive_tool_missing").to_string())
}

const CREATE_ZIP: &str = r#"
import os, sys, zipfile
dest = sys.argv[1]
sources = sys.argv[2:]
# Claim the destination atomically so a concurrent creator's file is never
# overwritten or cleaned up on failure.
try:
    fd = os.open(dest, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o666)
except FileExistsError:
    raise SystemExit("PARVAZ_DEST_EXISTS")
try:
    with os.fdopen(fd, "wb") as f:
        with zipfile.ZipFile(f, "w", zipfile.ZIP_DEFLATED) as z:
            for src in sources:
                src = src.rstrip("/") or "/"
                base = os.path.basename(src)
                if os.path.islink(src) or not os.path.isdir(src):
                    z.write(src, base)
                    continue
                z.write(src, base)
                for root, dirs, files in os.walk(src):
                    for name in sorted(dirs) + sorted(files):
                        p = os.path.join(root, name)
                        arc = os.path.join(base, os.path.relpath(p, src))
                        z.write(p, arc)
except BaseException:
    try:
        os.unlink(dest)
    except OSError:
        pass
    raise
"#;

const EXTRACT: &str = r#"
import os, shutil, sys, stat, zipfile, tarfile
archive, dest, kind = sys.argv[1], sys.argv[2], sys.argv[3]

def bad_name(name):
    n = name.replace("\\", "/")
    if n.startswith("/") or (len(n) > 1 and n[1] == ":"):
        return True
    return ".." in [p for p in n.split("/")]

def bad_link(member, target):
    t = target.replace("\\", "/")
    if t.startswith("/"):
        return True
    joined = os.path.normpath(os.path.join(os.path.dirname(member.replace("\\", "/")), t))
    return joined == ".." or joined.startswith("../") or os.path.isabs(joined)

def cleanup(path):
    def onerror(func, p, exc_info):
        try:
            os.chmod(p, stat.S_IRWXU)
            func(p)
        except OSError:
            pass
    shutil.rmtree(path, onerror=onerror)

# Claim the destination atomically. If it already exists, os.mkdir fails
# before we touch anything; on any later failure only the directory we
# created is removed.
try:
    os.mkdir(dest)
except FileExistsError:
    raise SystemExit("PARVAZ_DEST_EXISTS")
try:
    if kind == "zip":
        with zipfile.ZipFile(archive) as z:
            for info in z.infolist():
                if bad_name(info.filename):
                    raise SystemExit("unsafe")
                mode = info.external_attr >> 16
                if stat.S_ISLNK(mode):
                    target = z.read(info).decode("utf-8", "replace")
                    if bad_link(info.filename, target):
                        raise SystemExit("unsafe")
            for info in z.infolist():
                z.extract(info, dest)
    else:
        with tarfile.open(archive) as t:
            for m in t.getmembers():
                if bad_name(m.name):
                    raise SystemExit("unsafe")
                if (m.issym() or m.islnk()) and bad_link(m.name, m.linkname):
                    raise SystemExit("unsafe")
                if m.isdev():
                    raise SystemExit("unsafe")
            t.extractall(dest, filter="data")
except BaseException:
    cleanup(dest)
    raise
"#;

fn run_python(script: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let py = python()?;
    let out = Command::new(py)
        .arg("-c")
        .arg(script)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if err.contains("unsafe") || String::from_utf8_lossy(&out.stdout).contains("unsafe") {
        return Err(crate::i18n::tr("archive_unsafe").to_string());
    }
    if err.contains("PARVAZ_DEST_EXISTS") || err.contains("FileExistsError") {
        return Err(crate::i18n::tr("name_exists").to_string());
    }
    // tarfile raises FilterError for unsafe members.
    if err.contains("OutsideDestinationError")
        || err.contains("AbsolutePathError")
        || err.contains("LinkOutsideDestinationError")
        || err.contains("AbsoluteLinkError")
    {
        return Err(crate::i18n::tr("archive_unsafe").to_string());
    }
    Err(if err.is_empty() {
        format!("exit {}", out.status)
    } else {
        err.lines().last().unwrap_or(&err).to_string()
    })
}

pub fn create_zip(dest: &Path, sources: &[PathBuf]) -> Result<(), String> {
    if crate::undo::lexists(dest) {
        return Err(crate::i18n::tr("name_exists").to_string());
    }
    let mut args: Vec<&std::ffi::OsStr> = vec![dest.as_os_str()];
    for s in sources {
        args.push(s.as_os_str());
    }
    // The Python helper claims the file with O_EXCL and removes only the
    // file it created on failure, so a race with another creator is safe.
    run_python(CREATE_ZIP, &args)
}

pub fn extract(archive: &Path, dest: &Path, kind: ArchiveKind) -> Result<(), String> {
    if crate::undo::lexists(dest) {
        return Err(crate::i18n::tr("name_exists").to_string());
    }
    let kind = match kind {
        ArchiveKind::Zip => "zip",
        ArchiveKind::Tar => "tar",
    };
    // The Python helper creates the directory atomically and removes it on
    // failure only if it was the one that created it.
    run_python(
        EXTRACT,
        &[archive.as_os_str(), dest.as_os_str(), std::ffi::OsStr::new(kind)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "parvaz-archive-{}-{}-{}",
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
    fn archive_names() {
        assert_eq!(kind_of("a.ZIP"), Some(ArchiveKind::Zip));
        assert_eq!(kind_of("a.tar.gz"), Some(ArchiveKind::Tar));
        assert_eq!(kind_of("a.tgz"), Some(ArchiveKind::Tar));
        assert_eq!(kind_of("a.txt"), None);
        assert_eq!(extract_folder_name("photos.tar.gz"), "photos");
        assert_eq!(extract_folder_name("docs.zip"), "docs");
        assert_eq!(
            suggested_zip_name(&["notes.txt".into()], "home", "Archive"),
            "notes.txt.zip"
        );
        assert_eq!(
            suggested_zip_name(&["a".into(), "b".into()], "Projects", "Archive"),
            "Projects.zip"
        );
    }

    #[test]
    fn zip_round_trip_keeps_contents() {
        let dir = tmp("zip");
        let src = dir.join("folder");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("nested").join("f.txt"), b"hello").unwrap();
        fs::write(dir.join("top.txt"), b"top").unwrap();
        let zip = dir.join("out.zip");
        create_zip(&zip, &[src.clone(), dir.join("top.txt")]).unwrap();
        let dest = dir.join("unpacked");
        extract(&zip, &dest, ArchiveKind::Zip).unwrap();
        assert_eq!(fs::read(dest.join("folder/nested/f.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(dest.join("top.txt")).unwrap(), b"top");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_slip_is_rejected_and_cleaned_up() {
        let dir = tmp("slip");
        let zip = dir.join("evil.zip");
        let status = Command::new("python3")
            .arg("-c")
            .arg("import zipfile,sys\nz=zipfile.ZipFile(sys.argv[1],'w')\nz.writestr('../escape.txt','x')\nz.close()")
            .arg(&zip)
            .status()
            .unwrap();
        assert!(status.success());
        let dest = dir.join("out");
        let err = extract(&zip, &dest, ArchiveKind::Zip).unwrap_err();
        assert!(!err.is_empty());
        assert!(!dir.join("escape.txt").exists());
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_refuses_existing_destination_without_touching_it() {
        let dir = tmp("existing");
        let src = dir.join("payload.txt");
        fs::write(&src, b"payload").unwrap();
        let zip = dir.join("data.zip");
        create_zip(&zip, &[src]).unwrap();
        // An existing directory must be rejected and left completely intact.
        let dest = dir.join("existing-dir");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("keep.txt"), b"keep").unwrap();
        let err = extract(&zip, &dest, ArchiveKind::Zip).unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(fs::read(dest.join("keep.txt")).unwrap(), b"keep");
        // An existing file at the destination must survive too.
        let file_dest = dir.join("existing-file");
        fs::write(&file_dest, b"important").unwrap();
        let err = extract(&zip, &file_dest, ArchiveKind::Zip).unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(fs::read(&file_dest).unwrap(), b"important");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_zip_refuses_existing_destination_without_touching_it() {
        let dir = tmp("zip-existing");
        let src = dir.join("a.txt");
        fs::write(&src, b"a").unwrap();
        let dest = dir.join("out.zip");
        fs::write(&dest, b"original").unwrap();
        let err = create_zip(&dest, &[src]).unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(fs::read(&dest).unwrap(), b"original");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tar_gz_extracts() {
        let dir = tmp("tar");
        let src = dir.join("data");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), b"tar").unwrap();
        let archive = dir.join("data.tar.gz");
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&dir)
            .arg("data")
            .status()
            .unwrap();
        assert!(status.success());
        let dest = dir.join("out");
        extract(&archive, &dest, ArchiveKind::Tar).unwrap();
        assert_eq!(fs::read(dest.join("data/a.txt")).unwrap(), b"tar");
        let _ = fs::remove_dir_all(&dir);
    }
}
