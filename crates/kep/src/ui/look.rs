//! Light or dark, for every window of the app.

use gtk::{gio, prelude::*};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorMode { Light, Dark, System }

const DESKTOP: &str = "org.gnome.desktop.interface";

pub fn desktop() -> Option<gio::Settings> {
    gio::SettingsSchemaSource::default()?.lookup(DESKTOP, true)?;
    Some(gio::Settings::new(DESKTOP))
}

pub fn apply(window: &gtk::Window, mode: ColorMode, desktop: Option<&gio::Settings>) {
    let dark = match mode {
        ColorMode::Light => false,
        ColorMode::Dark => true,
        ColorMode::System => desktop.is_some_and(|d| d.string("color-scheme") == "prefer-dark"),
    };
    window.remove_css_class(if dark { "light" } else { "dark" });
    window.add_css_class(if dark { "dark" } else { "light" });
}
