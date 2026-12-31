//! Kep's settings, kept in the schema that comes with the extension, so both sides read the same ones.

use crate::ids::EXTENSION;
use crate::ui::image_column::ImageLayout;
use crate::ui::look::ColorMode;
use gtk::{gio, glib, prelude::*};
use kep_core::store::Limits;
use std::path::PathBuf;
use std::rc::Rc;

/// None when the extension's files are not on this computer. The defaults apply then.
#[derive(Clone)]
pub struct Config(Option<gio::Settings>);

pub fn extension_dirs() -> Vec<PathBuf> {
    std::iter::once(glib::user_data_dir()).chain(glib::system_data_dirs()).map(|d| d.join("gnome-shell/extensions")).collect()
}

impl Config {
    pub fn load() -> Rc<Config> {
        let schema = extension_dirs().into_iter().find_map(|d| {
            let dir = d.join(EXTENSION).join("schemas");
            gio::SettingsSchemaSource::from_directory(dir, gio::SettingsSchemaSource::default().as_ref(), false).ok()?.lookup("org.gnome.shell.extensions.kep", false)
        });
        Rc::new(Config(schema.map(|s| gio::Settings::new_full(&s, gio::SettingsBackend::NONE, None))))
    }

    pub fn settings(&self) -> Option<&gio::Settings> { self.0.as_ref() }
    pub fn on_change(&self, f: impl Fn(&str) + 'static) { if let Some(s) = &self.0 { s.connect_changed(None, move |_, key| f(key)); } }

    fn text(&self, key: &str) -> String { self.0.as_ref().map(|s| s.string(key).into()).unwrap_or_default() }
    pub fn color(&self) -> ColorMode { match self.text("color").as_str() { "light" => ColorMode::Light, "dark" => ColorMode::Dark, _ => ColorMode::System } }
    pub fn images(&self) -> ImageLayout { if self.text("image-column") == "large" { ImageLayout::Large } else { ImageLayout::Grid } }
    pub fn turned_on(&self) -> bool { self.0.as_ref().is_some_and(|s| s.boolean("turned-on")) }
    pub fn shortcut(&self) -> String {
        self.0.as_ref().and_then(|s| s.strv("open-history").first().map(|a| a.to_string())).unwrap_or_else(|| "<Super>v".into())
    }
    pub fn limits(&self) -> Limits {
        let Some(s) = &self.0 else { return Limits::default() };
        Limits { items: s.uint("max-items") as usize, total: s.uint("max-megabytes") as u64 * 1_000_000, ..Limits::default() }
    }
}
