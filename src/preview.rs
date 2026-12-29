// SPDX-License-Identifier: GPL-3.0-or-later
//! Right-hand preview pane: image preview, text preview and metadata.

use crate::i18n;
use crate::model::{self, FileData};
use gtk::gdk;
use gtk::gio;
use gtk::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::io::Read;

pub struct Preview {
    pub widget: gtk::Box,
    title: gtk::Label,
    stack: gtk::Stack,
    msg_icon: gtk::Image,
    msg_label: gtk::Label,
    icon: gtk::Image,
    picture: gtk::Picture,
    text_scroll: gtk::ScrolledWindow,
    text_label: gtk::Label,
    meta: gtk::Label,
    /// Bumped on every update so a finished background render of an older
    /// selection does not replace the current preview.
    generation: std::rc::Rc<std::cell::Cell<u64>>,
}

const MAX_TEXT_PREVIEW: u64 = 96 * 1024;
const MAX_TEXT_CHARS: usize = 6000;

impl Preview {
    pub fn new() -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 10);
        widget.add_css_class("parvaz-preview");
        widget.set_width_request(236);
        widget.set_hexpand(false);
        widget.set_vexpand(true);
        widget.set_margin_top(10);
        widget.set_margin_bottom(10);
        widget.set_margin_end(10);
        widget.set_margin_start(0);

        let title = gtk::Label::new(None);
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        title.set_max_width_chars(32);
        title.add_css_class("parvaz-preview-title");

        // Children of the preview must not report themselves as horizontally
        // expanding: otherwise the whole preview pane (via GtkBox's expand
        // propagation) would compete with the file list for extra width.
        let stack = gtk::Stack::new();
        stack.set_vexpand(true);

        // "message" page (no selection / multiple selection)
        let msg_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        msg_box.set_valign(gtk::Align::Center);
        msg_box.set_halign(gtk::Align::Center);
        msg_box.set_margin_start(10);
        msg_box.set_margin_end(10);
        let msg_icon = gtk::Image::from_icon_name("view-reveal-symbolic");
        msg_icon.set_pixel_size(44);
        msg_icon.add_css_class("dim-label");
        let msg_label = gtk::Label::new(Some(i18n::tr("preview_select")));
        msg_label.set_wrap(true);
        msg_label.set_justify(gtk::Justification::Center);
        msg_label.set_max_width_chars(26);
        msg_label.add_css_class("dim-label");
        msg_box.append(&msg_icon);
        msg_box.append(&msg_label);
        stack.add_named(&msg_box, Some("message"));

        // "icon" page
        let icon = gtk::Image::new();
        icon.set_pixel_size(88);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon.set_vexpand(true);
        stack.add_named(&icon, Some("icon"));

        // "image" page
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        picture.set_hexpand(false);
        picture.set_vexpand(true);
        picture.set_halign(gtk::Align::Fill);
        picture.set_size_request(-1, 160);
        stack.add_named(&picture, Some("image"));

        // "text" page
        let text_label = gtk::Label::new(None);
        text_label.set_xalign(0.0);
        text_label.set_yalign(0.0);
        text_label.set_wrap(true);
        text_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text_label.set_selectable(true);
        text_label.set_max_width_chars(34);
        text_label.add_css_class("parvaz-preview-text");
        let text_scroll = gtk::ScrolledWindow::new();
        text_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
                text_scroll.set_child(Some(&text_label));
        text_scroll.set_vexpand(true);
        text_scroll.set_size_request(-1, 140);
        text_scroll.add_css_class("parvaz-preview-textbox");
        stack.add_named(&text_scroll, Some("text"));

        let meta = gtk::Label::new(None);
        meta.set_xalign(0.0);
        meta.set_wrap(true);
        meta.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        meta.set_selectable(true);
        meta.set_max_width_chars(36);
        meta.add_css_class("parvaz-preview-meta");

        widget.append(&title);
        widget.append(&stack);
        widget.append(&meta);

        let preview = Self {
            widget,
            title,
            stack,
            msg_icon,
            msg_label,
            icon,
            picture,
            text_scroll,
            text_label,
            meta,
            generation: std::rc::Rc::new(std::cell::Cell::new(0)),
        };
        preview.clear();
        preview
    }

    pub fn clear(&self) {
        self.title.set_text("");
        self.title.set_tooltip_text(None);
        self.title.set_visible(false);
        self.msg_icon.set_icon_name(Some("view-reveal-symbolic"));
        self.msg_label.set_text(i18n::tr("preview_select"));
        self.meta.set_text("");
        self.meta.set_visible(false);
        self.stack.set_visible_child_name("message");
    }

    pub fn update(&self, selected: &[FileData]) {
        self.generation.set(self.generation.get().wrapping_add(1));
        match selected.len() {
            0 => self.clear(),
            1 => self.show_single(&selected[0]),
            n => {
                let total: u64 = selected.iter().map(|d| d.size).sum();
                let has_dir = selected.iter().any(|d| d.is_dir);
                self.title.set_text("");
                self.title.set_tooltip_text(None);
                self.title.set_visible(false);
                self.msg_icon.set_icon_name(Some("view-grid-symbolic"));
                let text = if has_dir {
                    i18n::selected_details(n, &model::format_size(total))
                } else {
                    i18n::selected_details(n, &model::format_size(total))
                };
                self.msg_label.set_text(&text);
                self.meta.set_text("");
                self.meta.set_visible(false);
                self.stack.set_visible_child_name("message");
            }
        }
    }

    fn show_single(&self, d: &FileData) {
        self.title.set_text(&d.name);
        self.title.set_tooltip_text(Some(&d.name));
        self.title.set_visible(true);
        self.meta.set_visible(true);

        let mut lines: Vec<String> = Vec::new();
        lines.push(format!("{}: {}", i18n::tr("preview_kind"), d.type_text));
        if !d.is_dir || d.is_trash {
            lines.push(format!("{}: {}", i18n::tr("preview_size"), model::format_size(d.size)));
        }
        if d.is_trash {
            lines.push(format!("{}: {}", i18n::tr("preview_deleted"), model::format_mtime_long(d.mtime)));
            let orig = d
                .orig_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .or_else(|| Some(d.location.clone()))
                .unwrap_or_default();
            if !orig.is_empty() {
                lines.push(format!("{}: {}", i18n::tr("preview_original"), orig));
            }
        } else {
            lines.push(format!("{}: {}", i18n::tr("preview_modified"), model::format_mtime_long(d.mtime)));
            lines.push(format!("{}: {}", i18n::tr("preview_location"), d.path.to_string_lossy()));
        }
        if !d.is_trash {
            let meta = crate::tags::get(&d.path);
            if !meta.tags.is_empty() {
                lines.push(format!("{}: {}", i18n::tr("tags"), meta.tags.join("، ")));
            }
            if meta.rating > 0 {
                lines.push(format!("{}: {}", i18n::tr("rating"), crate::tags::stars(meta.rating)));
            }
        }
        if d.is_symlink {
            if let Ok(target) = fs::read_link(&d.path) {
                lines.push(format!("{}: {}", i18n::tr("preview_symlink"), target.to_string_lossy()));
            }
        }

        // Folders: big icon + item count. Counting a large directory can be
        // slow on network/virtual mounts, so do it on a worker thread.
        if d.is_dir && !d.is_trash {
            self.set_icon("folder");
            self.meta.set_text(&lines.join("\n"));
            let generation = self.generation.get();
            let (tx, rx) = std::sync::mpsc::channel::<usize>();
            let src = d.path.clone();
            std::thread::spawn(move || {
                let count = fs::read_dir(&src).map(|rd| rd.count()).unwrap_or(0);
                let _ = tx.send(count);
            });
            let meta = self.meta.clone();
            let current = self.generation.clone();
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
                if current.get() != generation {
                    return gtk::glib::ControlFlow::Break;
                }
                match rx.try_recv() {
                    Ok(count) => {
                        let mut lines = lines.clone();
                        lines.insert(
                            1,
                            format!(
                                "{}: {}",
                                i18n::tr("preview_contains"),
                                i18n::preview_contains(count)
                            ),
                        );
                        meta.set_text(&lines.join("\n"));
                        gtk::glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
                }
            });
            return;
        }

        // Image previews (local files only). Decode on a worker thread so a
        // large photo never freezes the UI; keep the themed icon visible
        // until the texture is ready.
        if d.thumb_ok && !d.is_trash && d.path.is_file() {
            self.set_icon(&d.icon_name);
            self.meta.set_text(&lines.join("\n"));
            let generation = self.generation.get();
            let (tx, rx) = std::sync::mpsc::channel::<Option<crate::thumbs::RawImage>>();
            let src = d.path.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::thumbs::load_scaled(&src, 768));
            });
            let picture = self.picture.clone();
            let stack = self.stack.clone();
            let current = self.generation.clone();
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
                if current.get() != generation {
                    return gtk::glib::ControlFlow::Break;
                }
                match rx.try_recv() {
                    Ok(Some(raw)) => {
                        let texture = crate::thumbs::texture_from_raw(raw);
                        picture.set_paintable(Some(&texture));
                        stack.set_visible_child_name("image");
                        gtk::glib::ControlFlow::Break
                    }
                    Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        gtk::glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                }
            });
            return;
        }

        // Text previews.
        if !d.is_dir && !d.is_trash && is_text_like(&d.mime) {
            if let Some((text, truncated)) = read_text_preview(&d.path) {
                self.text_label.set_text(&text);
                self.stack.set_visible_child_name("text");
                let _ = self.text_scroll;
                if truncated {
                    lines.push(format!("({})", i18n::tr("preview_truncated")));
                }
                self.meta.set_text(&lines.join("\n"));
                return;
            }
        }

        // PDF and video previews: render the first page / a frame in the
        // background with pdftoppm or ffmpeg.
        if !d.is_dir && !d.is_trash && d.path.is_file() {
            let kind = if d.mime == "application/pdf" {
                Some(RenderKind::Pdf)
            } else if d.mime.starts_with("video/") {
                Some(RenderKind::Video)
            } else {
                None
            };
            if let Some(kind) = kind {
                self.set_icon(&d.icon_name);
                self.meta.set_text(&lines.join("\n"));
                let generation = self.generation.get();
                let (tx, rx) = std::sync::mpsc::channel::<Option<PathBuf>>();
                let src = d.path.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(render_preview(&src, kind));
                });
                let picture = self.picture.clone();
                let stack = self.stack.clone();
                let current = self.generation.clone();
                gtk::glib::timeout_add_local(std::time::Duration::from_millis(60), move || {
                    if current.get() != generation {
                        return gtk::glib::ControlFlow::Break;
                    }
                    match rx.try_recv() {
                        Ok(Some(png)) => {
                            if let Ok(texture) = gdk::Texture::from_filename(&png) {
                                picture.set_paintable(Some(&texture));
                                stack.set_visible_child_name("image");
                            }
                            gtk::glib::ControlFlow::Break
                        }
                        Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            gtk::glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    }
                });
                return;
            }
        }

        // Generic fallback: big themed icon.
        let icon_name = if d.is_trash {
            d.mime_icon_fallback()
        } else {
            d.icon_name.clone()
        };
        self.set_icon(&icon_name);
        if !d.is_dir && !d.is_trash && !is_text_like(&d.mime) {
            lines.push(i18n::tr("preview_binary").to_string());
        }
        self.meta.set_text(&lines.join("\n"));
    }

    fn set_icon(&self, icon_name: &str) {
        let icon = gio::ThemedIcon::new(icon_name);
        self.icon.set_from_gicon(&icon);
        self.stack.set_visible_child_name("icon");
    }
}

trait FileDataExt {
    fn mime_icon_fallback(&self) -> String;
}

impl FileDataExt for FileData {
    fn mime_icon_fallback(&self) -> String {
        if self.is_dir {
            "folder".to_string()
        } else {
            self.icon_name.clone()
        }
    }
}

fn is_text_like(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.ends_with("+xml")
        || mime.ends_with("+json")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/x-javascript"
                | "application/x-shellscript"
                | "application/x-python"
                | "application/x-perl"
                | "application/toml"
                | "application/x-yaml"
                | "application/yaml"
                | "application/x-desktop"
                | "application/x-zerosize"
        )
}

fn read_text_preview(path: &std::path::Path) -> Option<(String, bool)> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    let read = file.by_ref().take(MAX_TEXT_PREVIEW + 1).read_to_end(&mut buf).ok()?;
    let truncated_bytes = read > MAX_TEXT_PREVIEW as usize;
    if truncated_bytes {
        buf.truncate(MAX_TEXT_PREVIEW as usize);
    }
    // Binary heuristic: NUL bytes or many control characters.
    let sample = &buf[..buf.len().min(4096)];
    if sample.is_empty() {
        // Empty files are still valid text files; show an empty preview
        // instead of falling back to a "binary" icon.
        return Some((String::new(), false));
    }
    let mut control = 0usize;
    for &b in sample {
        if b == 0 {
            return None;
        }
        if b < 9 || (13 < b && b < 32) {
            control += 1;
        }
    }
    if control * 20 > sample.len() {
        return None;
    }
    // Avoid cutting a UTF-8 sequence in half at the limit.
    if truncated_bytes {
        trim_incomplete_utf8(&mut buf);
    }
    let mut text = String::from_utf8_lossy(&buf).to_string();
    let truncated_chars = text.chars().count() > MAX_TEXT_CHARS;
    if truncated_chars {
        text = text.chars().take(MAX_TEXT_CHARS).collect();
    }
    Some((text, truncated_bytes || truncated_chars))
}

/// Drop an incomplete multi-byte UTF-8 sequence at the end of `buf`.
fn trim_incomplete_utf8(buf: &mut Vec<u8>) {
    let mut back = 1;
    while back <= buf.len().min(4) {
        let b = buf[buf.len() - back];
        if b & 0xC0 == 0x80 {
            back += 1;
            continue;
        }
        let need = if b < 0x80 {
            1
        } else if b & 0xE0 == 0xC0 {
            2
        } else if b & 0xF0 == 0xE0 {
            3
        } else if b & 0xF8 == 0xF0 {
            4
        } else {
            1
        };
        if back < need {
            buf.truncate(buf.len() - back);
        }
        break;
    }
}

#[derive(Clone, Copy)]
enum RenderKind {
    Pdf,
    Video,
}

fn preview_cache_dir() -> PathBuf {
    gtk::glib::user_cache_dir().join("parvaz").join("previews")
}

fn cache_key(path: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(meta) = fs::metadata(path) {
        meta.len().hash(&mut h);
        if let Ok(m) = meta.modified() {
            m.hash(&mut h);
        }
    }
    format!("{:016x}", h.finish())
}

/// Render a PDF page or video frame to a cached PNG. Returns the PNG path.
fn render_preview(path: &Path, kind: RenderKind) -> Option<PathBuf> {
    let dir = preview_cache_dir();
    fs::create_dir_all(&dir).ok()?;
    let key = cache_key(path);
    let out = dir.join(format!("{key}.png"));
    if out.is_file() {
        return Some(out);
    }
    let status = match kind {
        RenderKind::Pdf => {
            let prefix = dir.join(&key);
            std::process::Command::new("pdftoppm")
                .args(["-f", "1", "-l", "1", "-png", "-singlefile", "-scale-to", "640"])
                .arg(path)
                .arg(&prefix)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
        }
        RenderKind::Video => std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-ss", "1"])
            .arg("-i")
            .arg(path)
            .args(["-frames:v", "1", "-vf", "scale=640:-2"])
            .arg(&out)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status(),
    };
    match status {
        Ok(st) if st.success() && out.is_file() => Some(out),
        _ => {
            // Very short videos: retry from the first frame.
            if matches!(kind, RenderKind::Video) {
                let st = std::process::Command::new("ffmpeg")
                    .args(["-y", "-loglevel", "error"])
                    .arg("-i")
                    .arg(path)
                    .args(["-frames:v", "1", "-vf", "scale=640:-2"])
                    .arg(&out)
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                if matches!(st, Ok(s) if s.success()) && out.is_file() {
                    return Some(out);
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn renders_pdf_first_page() {
        let dir = std::env::temp_dir().join(format!("parvaz-pdf-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let pdf = dir.join("doc.pdf");
        // Minimal valid one-page PDF.
        let body = "%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj
xref
0 4
0000000000 65535 f 
trailer<</Size 4/Root 1 0 R>>
startxref
0
%%EOF
";
        fs::write(&pdf, body).unwrap();
        if std::process::Command::new("pdftoppm")
            .arg("-v")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_err()
        {
            // poppler-utils is optional; the release image may not have it.
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let png = render_preview(&pdf, RenderKind::Pdf).expect("pdftoppm renders");
        assert!(fs::metadata(&png).unwrap().len() > 100);
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn empty_text_file_has_empty_preview() {
        let dir = std::env::temp_dir().join(format!(
            "parvaz-empty-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("empty.txt");
        fs::write(&path, b"").unwrap();
        let (text, truncated) = read_text_preview(&path).expect("empty text is previewable");
        assert!(text.is_empty());
        assert!(!truncated);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trim_incomplete_utf8_leaves_complete_chars() {
        let mut complete = "سلام".as_bytes().to_vec();
        trim_incomplete_utf8(&mut complete);
        assert_eq!(String::from_utf8(complete).unwrap(), "سلام");
        let bytes = "سلام".as_bytes();
        for cut in 1..bytes.len() {
            let mut partial = bytes[..cut].to_vec();
            trim_incomplete_utf8(&mut partial);
            assert!(std::str::from_utf8(&partial).is_ok(), "cut {cut}");
        }
    }

    #[test]
    fn read_text_preview_truncates_on_utf8_boundary() {
        let dir = std::env::temp_dir().join(format!(
            "parvaz-utf8-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.txt");
        // Make the byte at MAX_TEXT_PREVIEW land inside a 3-byte Persian char.
        let prefix_len = MAX_TEXT_PREVIEW as usize - 1;
        let mut content = vec![b'a'; prefix_len];
        content.extend_from_slice("سلام".as_bytes());
        fs::write(&path, content).unwrap();
        let (text, truncated) = read_text_preview(&path).expect("text preview");
        assert!(truncated);
        assert!(!text.contains('\u{fffd}'));
        let _ = fs::remove_dir_all(&dir);
    }

}