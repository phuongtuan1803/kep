//! Turning Kep on and off: the extension, the start at login and the shortcut.
//!
//! The extension starts the app too, and again if it stops. The start at login is for the day GNOME refuses the
//! extension: somebody has to say so.

use crate::config::{Config, extension_dirs};
use crate::i18n::{tr, tr1};
use crate::ids::{APP, EXTENSION};
use gtk::{gdk, gio, glib, prelude::*};

const CUSTOM_LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const PLACES: [&str; 5] = ["org.gnome.shell.keybindings", "org.gnome.desktop.wm.keybindings", "org.gnome.mutter.keybindings", "org.gnome.mutter.wayland.keybindings", CUSTOM_LIST];

/// Another use of the shortcut.
pub struct Use {
    folder: String, schema: String, path: String, key: String,
    /// What it does, in words.
    pub name: String,
    /// The shortcuts it keeps when Kep takes this one.
    pub keeps: Vec<String>,
}

type Accel = (gdk::Key, gdk::ModifierType);
fn parse(a: &str) -> Option<Accel> { gtk::accelerator_parse(a).map(|(k, m)| (k.to_lower(), m)).filter(|(k, _)| *k != gdk::Key::VoidSymbol) }

/// "Super+V"
pub fn label(accel: &str) -> String { parse(accel).map_or(accel.into(), |(k, m)| gtk::accelerator_get_label(k, m).into()) }

/// `folder` is empty for the schemas of the system.
fn open(folder: &str, schema: &str, path: &str) -> Option<gio::Settings> {
    let system = gio::SettingsSchemaSource::default()?;
    let source = if folder.is_empty() { system } else { gio::SettingsSchemaSource::from_directory(folder, Some(&system), false).ok()? };
    let schema = source.lookup(schema, true)?;
    Some(gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, Some(path).filter(|p| !p.is_empty())))
}

pub fn other_uses(accel: &str) -> Vec<Use> {
    let Some(wanted) = parse(accel) else { return vec![] };
    let mut found = vec![];
    let mut look = |folder: &str, id: &str| {
        let Some(s) = open(folder, id, "") else { return };
        let Some(schema) = s.settings_schema() else { return };
        for key in schema.list_keys() {
            let Some(all) = s.value(&key).get::<Vec<String>>() else { continue };
            if !all.iter().any(|a| parse(a) == Some(wanted)) { continue }
            // GNOME's own words for this one, the usual case, are not for users.
            let name = if key == "toggle-message-tray" { tr("Notification list").to_string() } else { schema.key(&key).summary().map_or(key.to_string(), |t| t.to_string()) };
            let keeps = all.iter().filter(|a| parse(a) != Some(wanted)).map(|a| label(a)).collect();
            found.push(Use { folder: folder.into(), schema: id.into(), path: String::new(), key: key.into(), name, keeps });
        }
    };
    for id in PLACES { look("", id) }
    // Other extensions keep their shortcuts in their own folders.
    let on = open("", "org.gnome.shell", "").map(|s| s.strv("enabled-extensions")).unwrap_or_default();
    for uuid in on.iter().filter(|u| u.as_str() != EXTENSION) {
        let Some(folder) = extension_dirs().into_iter().map(|d| d.join(uuid.as_str()).join("schemas")).find(|d| d.join("gschemas.compiled").exists()) else { continue };
        let Ok(source) = gio::SettingsSchemaSource::from_directory(&folder, None, false) else { continue };
        for id in source.list_schemas(false).0 { look(&folder.to_string_lossy(), &id) }
    }
    for path in open("", CUSTOM_LIST, "").map(|s| s.strv("custom-keybindings")).unwrap_or_default() {
        let Some(s) = open("", CUSTOM, &path) else { continue };
        if parse(&s.string("binding")) != Some(wanted) { continue }
        found.push(Use { folder: String::new(), schema: CUSTOM.into(), path: path.into(), key: "binding".into(), name: s.string("name").into(), keeps: vec![] });
    }
    found
}

/// One sentence for the user.
pub fn describe(u: &Use) -> String {
    let what = tr1("“{}” loses this shortcut", &u.name);
    if u.keeps.is_empty() { format!("{what}.") } else { format!("{what}{}.", tr1(" and keeps {}", u.keeps.join(", "))) }
}

pub fn extensions_are_off() -> bool { open("", "org.gnome.shell", "").is_some_and(|s| s.boolean("disable-user-extensions")) }

type Taken = (String, String, String, String, Option<String>, String);

/// Frees the shortcut for Kep and remembers how to give it back.
fn take(config: &gio::Settings, accel: &str) {
    let wanted = parse(accel);
    let mut taken: Vec<Taken> = config.value("taken-shortcuts").get().unwrap_or_default();
    for u in other_uses(accel) {
        let Some(s) = open(&u.folder, &u.schema, &u.path) else { continue };
        let before = s.user_value(&u.key).map(|v| v.print(true).to_string());
        let after = match s.value(&u.key).get::<Vec<String>>() {
            Some(all) => all.into_iter().filter(|a| parse(a) != wanted).collect::<Vec<_>>().to_variant(),
            None => "".to_variant(),
        };
        if s.set_value(&u.key, &after).is_ok() { taken.push((u.folder, u.schema, u.path, u.key, before, after.print(true).into())) }
    }
    let _ = config.set_value("taken-shortcuts", &taken.to_variant());
}

/// Puts the earlier values back, except where the user has changed them since.
fn give_back(config: &gio::Settings) {
    let taken: Vec<Taken> = config.value("taken-shortcuts").get().unwrap_or_default();
    for (folder, schema, path, key, before, after) in taken.into_iter().rev() {
        let Some(s) = open(&folder, &schema, &path) else { continue };
        let now = s.value(&key);
        if now.print(true) != after { continue }
        match before.and_then(|b| glib::Variant::parse(Some(now.type_()), &b).ok()) {
            Some(v) => { let _ = s.set_value(&key, &v); }
            None => s.reset(&key),
        }
    }
    config.reset("taken-shortcuts");
}

fn enable_extension(on: bool) {
    let Some(s) = open("", "org.gnome.shell", "") else { return };
    let edit = |key: &str, add: bool| {
        let mut all: Vec<String> = s.strv(key).iter().map(|e| e.to_string()).collect();
        let had = all.iter().any(|e| e == EXTENSION);
        if had == add { return }
        if add { all.push(EXTENSION.into()) } else { all.retain(|e| e != EXTENSION) }
        let _ = s.set_strv(key, all);
    };
    if on {
        edit("disabled-extensions", false);
        if s.boolean("disable-user-extensions") { let _ = s.set_boolean("disable-user-extensions", false); }
    }
    edit("enabled-extensions", on);
    gio::Settings::sync();
}

fn autostart_file() -> std::path::PathBuf { glib::user_config_dir().join("autostart").join(format!("{APP}.desktop")) }

fn start_at_login(on: bool) {
    let file = autostart_file();
    let done = if on {
        // TryExec makes GNOME ignore the entry once Kep is uninstalled.
        let entry = "[Desktop Entry]\nType=Application\nName=Kep\nExec=kep --service\nTryExec=kep\nNoDisplay=true\n";
        file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, entry))
    } else {
        std::fs::remove_file(&file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    };
    if let Err(e) = done { eprintln!("Kep: {}: {e}", file.display()) }
}

pub fn turn_on(config: &Config) {
    let Some(c) = config.settings() else { return };
    take(c, &config.shortcut());
    let _ = c.set_boolean("turned-on", true);
    start_at_login(true);
    enable_extension(true);
}

pub fn turn_off(config: &Config) {
    let Some(c) = config.settings() else { return };
    // First, so that nobody is without the shortcut while two programs want it.
    enable_extension(false);
    start_at_login(false);
    give_back(c);
    let _ = c.set_boolean("turned-on", false);
    gio::Settings::sync();
}

pub enum Refused { Never(String), Used(String) }

/// `anyway` takes the shortcut from whatever uses it now.
pub fn change_shortcut(config: &Config, accel: &str, anyway: bool) -> Result<(), Refused> {
    let Some(c) = config.settings() else { return Ok(()) };
    if parse(accel) == parse(&config.shortcut()) { return Ok(()) }
    let combined = gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK;
    if parse(accel).is_none_or(|(_, m)| !m.intersects(combined)) { return Err(Refused::Never(tr("Use a combination with Super, Ctrl or Alt.").into())) }
    if parse(accel) == parse("<Control>v") { return Err(Refused::Never(tr("Ctrl+V has to stay free for pasting.").into())) }
    if !anyway && let Some(u) = other_uses(accel).first() { return Err(Refused::Used(describe(u))) }
    let _ = c.set_strv("open-history", [accel]);
    // While Kep is off, nothing is taken from anybody. Turning it on does that.
    if config.turned_on() { give_back(c); take(c, accel) }
    gio::Settings::sync();
    Ok(())
}
