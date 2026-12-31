//! Puts a history item on the clipboard.

use gtk::{gdk, glib, prelude::*};
use kep_core::content::{Content, OWN, TEXT};

/// All formats of the item, or only its text. The extra format tells Kep that the copy is its own.
pub fn put(content: &Content) -> bool {
    let Some(display) = gdk::Display::default() else { return false };
    let mut parts: Vec<gdk::ContentProvider> = content.formats.iter()
        .map(|(mime, data)| gdk::ContentProvider::for_bytes(mime, &glib::Bytes::from(data))).collect();
    // Some programs ask only for the older names of plain text.
    if let Some(t) = content.formats.iter().find(|(m, _)| m == TEXT) {
        parts.push(gdk::ContentProvider::for_bytes("text/plain", &glib::Bytes::from(&t.1)));
    }
    parts.push(gdk::ContentProvider::for_bytes(OWN, &glib::Bytes::from_static(b"1")));
    display.clipboard().set_content(Some(&gdk::ContentProvider::new_union(&parts))).is_ok()
}

/// `None` when the item has no text, like an image.
pub fn plain(content: &Content) -> Option<Content> {
    content.plain_text().map(|t| Content { formats: vec![(TEXT.into(), t.into_bytes())] })
}
