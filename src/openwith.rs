// SPDX-License-Identifier: GPL-3.0-or-later
//! "Open With" helpers: resolve a file's content type, list the installed
//! applications that can handle it, and launch the chosen application.

use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;
use std::path::{Path, PathBuf};

/// Content type of `path`, using file metadata when available and falling
/// back to GLib's filename-extension guess.
pub fn content_type_for(path: &Path) -> String {
    let file = gio::File::for_path(path);
    if let Ok(info) = file.query_info(
        "standard::content-type",
        gio::FileQueryInfoFlags::NONE,
        None::<&gio::Cancellable>,
    ) {
        if let Some(ct) = info.content_type() {
            if !ct.is_empty() {
                return ct.to_string();
            }
        }
    }
    let (guessed, _) = gio::content_type_guess(Some(path), None);
    let guessed = guessed.to_string();
    if guessed.is_empty() {
        "application/octet-stream".to_string()
    } else {
        guessed
    }
}

fn app_key(app: &gio::AppInfo) -> String {
    app.id()
        .map(|s| s.to_string())
        .or_else(|| app.executable().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_else(|| app.name().to_string())
}

/// Installed applications registered for `content_type`, with the current
/// default first, then other recommended handlers, then alphabetical order.
pub fn applications_for(content_type: &str) -> Vec<gio::AppInfo> {
    let default = gio::AppInfo::default_for_type(content_type, false);
    let recommended = gio::AppInfo::recommended_for_type(content_type);
    let usable = |app: &gio::AppInfo| {
        app.should_show() && (app.supports_files() || app.supports_uris())
    };

    let mut apps: Vec<gio::AppInfo> = gio::AppInfo::all_for_type(content_type)
        .into_iter()
        .filter(usable)
        .collect();
    if let Some(def) = &default {
        if usable(def) && !apps.iter().any(|a| a.equal(def)) {
            apps.insert(0, def.clone());
        }
    }

    let mut seen = Vec::new();
    apps.retain(|app| {
        let key = app_key(app);
        if seen.iter().any(|k| k == &key) {
            false
        } else {
            seen.push(key);
            true
        }
    });

    apps.sort_by(|a, b| {
        let key = |app: &gio::AppInfo| {
            let is_default = default.as_ref().map(|d| d.equal(app)).unwrap_or(false);
            let is_recommended = recommended.iter().any(|r| r.equal(app));
            (
                !is_default,
                !is_recommended,
                app.name().to_lowercase(),
            )
        };
        key(a).cmp(&key(b))
    });
    apps
}

/// Launch `paths` in `app`, preferring URI arguments when the application
/// supports them (required by sandboxed/Flatpak apps) and file arguments
/// otherwise.
pub fn launch(app: &gio::AppInfo, paths: &[PathBuf]) -> Result<(), glib::Error> {
    if app.supports_uris() || !app.supports_files() {
        let uris: Vec<String> = paths
            .iter()
            .map(|p| gio::File::for_path(p).uri().to_string())
            .collect();
        let refs: Vec<&str> = uris.iter().map(String::as_str).collect();
        app.launch_uris(&refs, None::<&gio::AppLaunchContext>)
    } else {
        let files: Vec<gio::File> = paths.iter().map(|p| gio::File::for_path(p)).collect();
        app.launch(&files, None::<&gio::AppLaunchContext>)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_content_type_for_missing_video_file() {
        assert_eq!(
            content_type_for(Path::new("/nonexistent/parvaz-clip.mp4")),
            "video/mp4"
        );
    }

    #[test]
    fn unknown_type_has_no_registered_apps() {
        assert!(applications_for("application/x-parvaz-no-such-type").is_empty());
    }
}
