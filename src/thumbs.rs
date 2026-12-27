// SPDX-License-Identifier: GPL-3.0-or-later
//! Asynchronous image thumbnails for the icon (grid) view.
//!
//! Decoding happens on a worker thread (`gdk_pixbuf` loads are safe off the
//! main thread); the raw pixels travel back through a channel, are rebuilt
//! into a texture on the main thread, and are swapped into the grid cell —
//! but only if that cell still shows the same file, since the list view
//! recycles its row widgets.

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// A decoded, scaled image that is safe to move between threads.
struct RawImage {
    path: PathBuf,
    pixels: Vec<u8>,
    width: i32,
    height: i32,
    rowstride: i32,
    has_alpha: bool,
    bits_per_sample: i32,
    colorspace: gdk::gdk_pixbuf::Colorspace,
}

/// Load a thumbnail of `path` (scaled down to `size` x `size`) in the
/// background and show it in `cell` once ready, provided the cell still
/// displays that path.
pub fn load_for_cell(path: &Path, size: i32, cell: &gtk::Box) {
    let want = path.to_path_buf();
    let (tx, rx) = mpsc::channel::<RawImage>();
    let p = want.clone();
    std::thread::spawn(move || {
        // from_file_at_scale lets the image loader decode at a reduced
        // size, which is far cheaper than decoding the full picture.
        let Ok(pixbuf) = gdk::gdk_pixbuf::Pixbuf::from_file_at_scale(&p, size, size, true) else {
            return;
        };
        let raw = RawImage {
            pixels: unsafe { pixbuf.pixels().to_vec() },
            width: pixbuf.width(),
            height: pixbuf.height(),
            rowstride: pixbuf.rowstride(),
            has_alpha: pixbuf.has_alpha(),
            bits_per_sample: pixbuf.bits_per_sample(),
            colorspace: pixbuf.colorspace(),
            path: p,
        };
        let _ = tx.send(raw);
    });

    let cell_weak = cell.downgrade();
    glib::timeout_add_local(Duration::from_millis(30), move || {
        // Stop as soon as the cell has been recycled for another item.
        let still_showing = cell_weak
            .upgrade()
            .and_then(|c| {
                unsafe { c.data::<PathBuf>("parvaz-thumb-path") }
                    .map(|ptr| unsafe { (*ptr.as_ptr()) == want })
            })
            .unwrap_or(false);
        if !still_showing {
            return glib::ControlFlow::Break;
        }
        match rx.try_recv() {
            Ok(raw) => {
                if let Some(cell) = cell_weak.upgrade() {
                    let pixbuf = gdk::gdk_pixbuf::Pixbuf::from_bytes(
                        &glib::Bytes::from(raw.pixels.as_slice()),
                        raw.colorspace,
                        raw.has_alpha,
                        raw.bits_per_sample,
                        raw.width,
                        raw.height,
                        raw.rowstride,
                    );
                    let texture = gdk::Texture::for_pixbuf(&pixbuf);
                    show_thumbnail(&cell, &texture, size);
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

/// Replace the icon image (the cell's first child) with the thumbnail.
fn show_thumbnail(cell: &gtk::Box, texture: &gdk::Texture, size: i32) {
    let picture = gtk::Picture::new();
    picture.set_content_fit(gtk::ContentFit::Contain);
    picture.set_paintable(Some(texture));
    picture.set_size_request(size, size);
    picture.set_halign(gtk::Align::Center);
    picture.set_valign(gtk::Align::Center);
    picture.set_margin_top(6);
    if let Some(first) = cell.first_child() {
        cell.insert_child_after(&picture, Some(&first));
        cell.remove(&first);
    } else {
        cell.append(&picture);
    }
}