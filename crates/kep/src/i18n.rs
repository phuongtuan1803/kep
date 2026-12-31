//! Interface texts. English is in the code; other languages are in po/ and built in.

use std::collections::HashMap;
use std::sync::OnceLock;

static VI: &str = include_str!("../../../po/vi.po");

pub fn tr(text: &'static str) -> &'static str {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let language = gtk::glib::language_names().iter().any(|l| l.as_str() == "vi");
        if language { parse(VI) } else { HashMap::new() }
    });
    table.get(text).copied().unwrap_or(text)
}

pub fn tr1(text: &'static str, value: impl std::fmt::Display) -> String { tr(text).replacen("{}", &value.to_string(), 1) }

/// Reads the simple part of the format that these files use: one line per text and no escapes.
fn parse(po: &'static str) -> HashMap<&'static str, &'static str> {
    let quoted = |l: &'static str, key: &str| l.strip_prefix(key)?.trim().strip_prefix('"')?.strip_suffix('"');
    let mut out = HashMap::new();
    let mut id = "";
    for line in po.lines() {
        if let Some(t) = quoted(line, "msgid ") { id = t }
        if let Some(t) = quoted(line, "msgstr ") && !id.is_empty() && !t.is_empty() { out.insert(id, t); }
    }
    out
}

/// How long ago something was used.
pub fn age(used_at: i64) -> String {
    let now = gtk::glib::real_time() / 1_000_000;
    let day = |t: i64| gtk::glib::DateTime::from_unix_local(t).map(|d| d.year() * 366 + d.day_of_year()).unwrap_or(0);
    let s = (now - used_at).max(0);
    match s {
        0..60 => tr("now").into(),
        60..3600 => tr1("{} min", s / 60),
        _ if day(now) == day(used_at) || s < 6 * 3600 => tr1("{} h", s / 3600),
        _ if s < 48 * 3600 && day(now - 24 * 3600) == day(used_at) => tr("yesterday").into(),
        _ => tr1("{} days", (s / 86400).max(2)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_text_in_the_code_is_translated() {
        let table = parse(VI);
        let mut missing = vec![];
        for dir in ["src", "src/ui"] {
            for f in std::fs::read_dir(format!("{}/{dir}", env!("CARGO_MANIFEST_DIR"))).unwrap().flatten() {
                let Ok(code) = std::fs::read_to_string(f.path()) else { continue };
                for start in ["tr(\"", "tr1(\""] {
                    for part in code.split(start).skip(1) {
                        let text = &part[..part.find('"').unwrap()];
                        if !text.is_empty() && !table.contains_key(text) && !code.contains(&format!("split({text}")) { missing.push(text.to_string()) }
                    }
                }
            }
        }
        missing.retain(|t| !t.contains('\\') && t.trim() != ",");
        assert!(missing.is_empty(), "{missing:?}");
    }
}
