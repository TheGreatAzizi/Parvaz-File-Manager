// SPDX-License-Identifier: GPL-3.0-or-later
//! Bundled interface font.
//!
//! Parvaz ships Vazirmatn (SIL Open Font License 1.1, see
//! data/fonts/Vazirmatn-OFL.txt) inside the binary. At startup the font files
//! are written to the user cache and registered with fontconfig for this
//! process only (`FcConfigAppFontAddFile`), so the interface uses Vazirmatn
//! even when it is not installed on the system. Nothing is installed into the
//! user's or the system's font directories.

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

#[link(name = "fontconfig")]
extern "C" {
    fn FcConfigGetCurrent() -> *mut std::ffi::c_void;
    fn FcConfigAppFontAddFile(config: *mut std::ffi::c_void, file: *const std::ffi::c_char) -> i32;
}

pub const FAMILY: &str = "Vazirmatn";

const FILES: &[(&str, &[u8])] = &[
    (
        "Vazirmatn-Regular.ttf",
        include_bytes!("../data/fonts/Vazirmatn-Regular.ttf"),
    ),
    (
        "Vazirmatn-Bold.ttf",
        include_bytes!("../data/fonts/Vazirmatn-Bold.ttf"),
    ),
];

/// Directory the bundled fonts are extracted to.
pub fn cache_dir() -> PathBuf {
    gtk::glib::user_cache_dir().join("parvaz").join("fonts")
}

/// Extract and register the bundled fonts. Returns how many files were
/// registered with fontconfig. Call once, after GTK is initialised and
/// before any window is built.
pub fn install() -> usize {
    let dir = cache_dir();
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("parvaz: cannot create font cache {}: {e}", dir.display());
        return 0;
    }
    let mut registered = 0;
    for (name, bytes) in FILES {
        let path = dir.join(name);
        let same = fs::metadata(&path).map(|m| m.len() == bytes.len() as u64).unwrap_or(false);
        if !same {
            if let Err(e) = fs::write(&path, bytes) {
                eprintln!("parvaz: cannot write bundled font {}: {e}", path.display());
                continue;
            }
        }
        if add_app_font(&path) {
            registered += 1;
        }
    }
    registered
}

fn add_app_font(path: &std::path::Path) -> bool {
    let Ok(c) = CString::new(path.to_string_lossy().as_bytes()) else {
        return false;
    };
    // SAFETY: fontconfig is initialised by GTK/Pango before this runs; the
    // path is a valid NUL-terminated string that lives for the call.
    unsafe {
        let cfg = FcConfigGetCurrent();
        if cfg.is_null() {
            return false;
        }
        FcConfigAppFontAddFile(cfg, c.as_ptr()) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_are_truetype() {
        for (name, bytes) in FILES {
            assert!(bytes.len() > 10_000, "{name} looks truncated");
            assert_eq!(&bytes[..4], &[0x00, 0x01, 0x00, 0x00], "{name} is not TrueType");
        }
    }

    #[test]
    fn license_is_ofl() {
        let ofl = include_str!("../data/fonts/Vazirmatn-OFL.txt");
        assert!(ofl.contains("SIL Open Font License, Version 1.1"));
    }
}
