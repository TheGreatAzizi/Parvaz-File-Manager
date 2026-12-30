// SPDX-License-Identifier: GPL-3.0-or-later
//! Bundled interface fonts.
//!
//! Parvaz ships **Vazirmatn** for Persian and **Inter** for English/Latin
//! text (both under the SIL Open Font License 1.1, see
//! `data/fonts/Vazirmatn-OFL.txt` and `data/fonts/Inter-OFL.txt`) inside the
//! binary. At startup the font files are written to the user cache and
//! registered with fontconfig for this process only
//! (`FcConfigAppFontAddFile`), so the interface uses the bundled fonts even
//! when they are not installed on the system. Nothing is installed into the
//! user's or the system's font directories.

use crate::i18n::Lang;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

#[link(name = "fontconfig")]
extern "C" {
    fn FcConfigGetCurrent() -> *mut std::ffi::c_void;
    fn FcConfigAppFontAddFile(config: *mut std::ffi::c_void, file: *const std::ffi::c_char) -> i32;
}

/// Family name for Persian (and Arabic-script) interface text.
pub const FA_FAMILY: &str = "Vazirmatn";
/// Family name for English/Latin interface text.
pub const EN_FAMILY: &str = "Inter";

const FILES: &[(&str, &[u8])] = &[
    (
        "Vazirmatn-Regular.ttf",
        include_bytes!("../data/fonts/Vazirmatn-Regular.ttf"),
    ),
    (
        "Vazirmatn-Bold.ttf",
        include_bytes!("../data/fonts/Vazirmatn-Bold.ttf"),
    ),
    (
        "Inter-Regular.ttf",
        include_bytes!("../data/fonts/Inter-Regular.ttf"),
    ),
    (
        "Inter-Medium.ttf",
        include_bytes!("../data/fonts/Inter-Medium.ttf"),
    ),
    (
        "Inter-SemiBold.ttf",
        include_bytes!("../data/fonts/Inter-SemiBold.ttf"),
    ),
    (
        "Inter-Bold.ttf",
        include_bytes!("../data/fonts/Inter-Bold.ttf"),
    ),
];

/// The primary interface font family for a language, with the other bundled
/// family as fallback (useful for mixed Latin/Persian file names).
pub fn families(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::Fa => (FA_FAMILY, EN_FAMILY),
        Lang::En => (EN_FAMILY, FA_FAMILY),
    }
}

/// CSS rule selecting the bundled interface fonts for the active language.
/// Appended to the generated theme before `data/style.css`.
pub fn font_css() -> String {
    let (primary, fallback) = families(crate::i18n::lang());
    format!(
        "/* Bundled interface fonts (SIL OFL 1.1): {primary} with {fallback} fallback. */\n\
         window,\npopover,\ntooltip,\nmenu {{\n  font-family: \"{primary}\", \"{fallback}\", sans-serif;\n}}\n"
    )
}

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
        assert!(FILES.iter().any(|(name, _)| name.starts_with("Vazirmatn-")));
        for weight in ["Regular", "Medium", "SemiBold", "Bold"] {
            let expected = format!("Inter-{weight}.ttf");
            assert!(
                FILES.iter().any(|(name, _)| *name == expected.as_str()),
                "missing {expected}"
            );
        }
    }

    #[test]
    fn licenses_are_ofl() {
        let vazirmatn = include_str!("../data/fonts/Vazirmatn-OFL.txt");
        assert!(vazirmatn.contains("SIL Open Font License, Version 1.1"));
        let inter = include_str!("../data/fonts/Inter-OFL.txt");
        assert!(inter.contains("SIL Open Font License, Version 1.1"));
        assert!(inter.contains("The Inter Project Authors"));
    }

    #[test]
    fn font_css_selects_language_specific_family() {
        let en = {
            let (primary, fallback) = families(Lang::En);
            format!("\"{primary}\", \"{fallback}\"")
        };
        assert_eq!(en, "\"Inter\", \"Vazirmatn\"");
        let fa = {
            let (primary, fallback) = families(Lang::Fa);
            format!("\"{primary}\", \"{fallback}\"")
        };
        assert_eq!(fa, "\"Vazirmatn\", \"Inter\"");
        let css = font_css();
        assert!(css.contains("font-family:"));
        assert!(css.contains("Vazirmatn") && css.contains("Inter"));
    }
}
