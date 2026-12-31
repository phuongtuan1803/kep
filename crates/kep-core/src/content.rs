//! What a copy contains and what kind of item it becomes.

pub const TEXT: &str = "text/plain;charset=utf-8";
pub const HTML: &str = "text/html";
pub const URI_LIST: &str = "text/uri-list";
pub const GNOME_FILES: &str = "x-special/gnome-copied-files";
/// The only format VS Code offers for files copied in its explorer, and the only one it reads there.
pub const VSCODE_FILES: &str = "code/file-list";
/// Password managers offer this format next to a secret.
pub const SECRET: &str = "x-kde-passwordManagerHint";
/// Kep offers this format next to everything it puts on the clipboard.
pub const OWN: &str = "application/x-kep-item";

const TEXT_NAMES: [&str; 5] = [TEXT, "text/plain;charset=UTF-8", "UTF8_STRING", "text/plain", "STRING"];
const IMAGES: [&str; 5] = ["image/png", "image/webp", "image/jpeg", "image/gif", "image/bmp"];

/// One name for all the ways a program can offer plain text.
pub(crate) fn format_key(mime: &str) -> &str { if TEXT_NAMES.contains(&mime) { TEXT } else { mime } }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind { Text, RichText, Link, Code, Color, Image, Files }

impl Kind {
    pub(crate) fn from_number(n: u8) -> Kind {
        [Kind::Text, Kind::RichText, Kind::Link, Kind::Code, Kind::Color, Kind::Image, Kind::Files]
            .into_iter().find(|k| *k as u8 == n).unwrap_or(Kind::Text)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content { pub formats: Vec<(String, Vec<u8>)> }

impl Content {
    pub fn get(&self, mime: &str) -> Option<&[u8]> {
        self.formats.iter().find(|(m, _)| m == mime).map(|(_, d)| d.as_slice())
    }

    fn text(&self) -> Option<String> {
        let raw = TEXT_NAMES.iter().find_map(|m| self.get(m));
        raw.map(|d| String::from_utf8_lossy(d).into_owned())
            .or_else(|| self.get(HTML).map(|d| strip_html(&String::from_utf8_lossy(d))))
    }

    pub fn image(&self) -> Option<(&str, &[u8])> {
        self.formats.iter().find(|(m, _)| m.starts_with("image/")).map(|(m, d)| (m.as_str(), d.as_slice()))
    }

    /// `None` when there is nothing worth recording.
    pub fn kind(&self) -> Option<Kind> {
        if !self.files().is_empty() { return Some(Kind::Files) }
        let text = self.text().filter(|t| !t.trim().is_empty());
        match text {
            Some(_) if self.get(HTML).is_some() => Some(Kind::RichText),
            Some(t) => Some(classify(t.trim())),
            None => self.image().map(|_| Kind::Image),
        }
    }

    pub fn files(&self) -> Vec<String> {
        self.file_uris().iter().filter_map(|u| u.strip_prefix("file://")).map(percent_decode).collect()
    }

    fn file_uris(&self) -> Vec<String> {
        let raw = [URI_LIST, GNOME_FILES, VSCODE_FILES].iter().find_map(|m| self.get(m)).unwrap_or_default();
        String::from_utf8_lossy(raw).lines().map(str::trim).filter(|l| l.starts_with("file://")).map(String::from).collect()
    }

    /// Files become paths, one per line. An image alone has no text.
    pub fn plain_text(&self) -> Option<String> {
        let files = self.files();
        if files.is_empty() { self.text() } else { Some(files.join("\n")) }
    }

    /// Identifies the content by its kind's main format.
    pub fn hash(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        match self.kind() {
            Some(Kind::Files) => h.update(b"files\0").update(self.files().join("\0").as_bytes()),
            Some(Kind::Image) => h.update(b"image\0").update(self.image().map_or(&[], |(_, d)| d)),
            Some(Kind::RichText) => h.update(b"html\0").update(self.get(HTML).unwrap_or_default()),
            _ => h.update(b"text\0").update(self.text().unwrap_or_default().as_bytes()),
        };
        *h.finalize().as_bytes()
    }

    /// A stored "cut" is offered as "copy", so history never moves the user's files. Files are offered in the format
    /// of every program, whichever one they came from.
    pub fn for_paste(&self) -> Content {
        let mut c = self.clone();
        for (m, d) in &mut c.formats {
            if m == GNOME_FILES && d.starts_with(b"cut\n") { d.splice(..3, *b"copy"); }
        }
        let uris = self.file_uris();
        if !uris.is_empty() {
            for (m, d) in [(URI_LIST, uris.join("\r\n") + "\r\n"), (GNOME_FILES, format!("copy\n{}", uris.join("\n"))), (VSCODE_FILES, uris.join("\n"))] {
                if c.get(m).is_none() { c.formats.push((m.into(), d.into_bytes())) }
            }
        }
        c
    }
}

/// The formats worth reading out of those offered, in the names they were offered under.
pub fn wanted_formats(offered: &[String]) -> Vec<String> {
    let has = |m: &&str| offered.iter().any(|o| o == *m);
    let first = |names: &[&'static str]| names.iter().copied().find(|m| has(&m));
    [first(&TEXT_NAMES), first(&[HTML]), first(&IMAGES), first(&[URI_LIST]), first(&[GNOME_FILES]), first(&[VSCODE_FILES])]
        .into_iter().flatten().map(String::from).collect()
}

fn classify(t: &str) -> Kind {
    let one_word = !t.contains(char::is_whitespace);
    if one_word && ["http://", "https://", "ftp://", "mailto:"].iter().any(|p| t.starts_with(p)) { return Kind::Link }
    if is_color(t) { return Kind::Color }
    if looks_like_code(t) { Kind::Code } else { Kind::Text }
}

fn is_color(t: &str) -> bool {
    if let Some(hex) = t.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    let t = t.to_ascii_lowercase();
    ["rgb(", "rgba(", "hsl(", "hsla("].iter().any(|p| t.starts_with(p)) && t.ends_with(')') && t.len() < 60
}

fn looks_like_code(t: &str) -> bool {
    const MARKS: [&str; 10] = [";", "{", "}", "()", "=>", "::", "==", "</", "$(", "->"];
    // Lowercase commands and uppercase SQL: ordinary sentences start with a capital or are not followed by these.
    const STARTS: [&str; 26] = ["cargo ", "git ", "sudo ", "npm ", "npx ", "pip ", "docker ", "kubectl ", "curl ", "cd ",
        "ls ", "ssh ", "python3 ", "apt ", "SELECT ", "INSERT ", "UPDATE ", "DELETE ", "CREATE ", "fn ", "def ", "const ",
        "import ", "#include", "#!/", "<?"];
    let head: String = t.chars().take(4000).collect();
    MARKS.iter().filter(|m| head.contains(*m)).count() >= 2 || STARTS.iter().any(|s| head.starts_with(s))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten()
            .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match hex { Some(v) => { out.push(v); i += 3 } None => { out.push(b[i]); i += 1 } }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Enough for a preview and for plain paste when a program offers only HTML.
fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find('>') else { rest = ""; break };
        let tag = rest[i + 1..i + end].to_ascii_lowercase();
        let name = tag.split(|c: char| c.is_whitespace() || c == '/').find(|s| !s.is_empty()).unwrap_or("");
        rest = &rest[i + end + 1..];
        if matches!(name, "script" | "style") && !tag.starts_with('/') {
            let close = format!("</{name}");
            rest = rest.to_ascii_lowercase().find(&close).map_or("", |j| &rest[j..]);
        } else if name == "br" || (tag.starts_with('/') && matches!(name, "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3")) {
            out.push('\n');
        }
    }
    out.push_str(rest);
    for (e, c) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")] {
        out = out.replace(e, c);
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(formats: &[(&str, &str)]) -> Content {
        Content { formats: formats.iter().map(|(m, d)| (m.to_string(), d.as_bytes().to_vec())).collect() }
    }
    fn text(t: &str) -> Content { c(&[(TEXT, t)]) }
    fn v(s: &[&str]) -> Vec<String> { s.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn files_copied_in_vs_code_are_files_like_any_other() {
        assert_eq!(wanted_formats(&v(&["code/file-list"])), ["code/file-list"]);
        let code = c(&[("code/file-list", "file:///tmp/a%20b.txt\nfile:///tmp/c")]);
        assert_eq!(code.kind(), Some(Kind::Files));
        assert_eq!(code.files(), ["/tmp/a b.txt", "/tmp/c"]);
        assert_eq!(code.hash(), c(&[(URI_LIST, "file:///tmp/a%20b.txt\r\nfile:///tmp/c\r\n")]).hash());
        // Files on another computer have no path here.
        assert_eq!(c(&[("code/file-list", "vscode-remote://ssh/x")]).kind(), None);
    }
    #[test]
    fn pasted_files_fit_every_program() {
        let uris = "file:///tmp/a%20b.txt\nfile:///tmp/c";
        let all = [("code/file-list", uris.to_string()), (URI_LIST, uris.replace('\n', "\r\n") + "\r\n"), (GNOME_FILES, format!("copy\n{uris}"))];
        for (from, data) in &all {
            let p = c(&[(from, data)]).for_paste();
            for (m, d) in &all { assert_eq!(p.get(m), Some(d.as_bytes()), "{from} -> {m}") }
        }
        assert_eq!(text("x").for_paste(), text("x"));
    }
    #[test]
    fn kinds_of_text() {
        for (t, k) in [
            ("  \n", None),
            ("https://docs.gtk.org/x", Some(Kind::Link)),
            ("see https://a.b now", Some(Kind::Text)),
            ("#0F6E56", Some(Kind::Color)),
            ("#12", Some(Kind::Text)),
            ("SELECT id FROM clips;", Some(Kind::Code)),
            ("cargo build --release", Some(Kind::Code)),
            ("fn main() { run(); }", Some(Kind::Code)),
            ("Họp nhóm lúc 9 giờ", Some(Kind::Text)),
            ("Git is a tool I like", Some(Kind::Text)),
        ] { assert_eq!(text(t).kind(), k, "{t:?}"); }
    }
    #[test]
    fn kinds_of_mixed_content() {
        assert_eq!(c(&[("text/html", "<b>a</b>"), (TEXT, "a")]).kind(), Some(Kind::RichText));
        assert_eq!(c(&[("text/html", "<table>"), ("image/png", "x"), (TEXT, "1\t2")]).kind(), Some(Kind::RichText));
        assert_eq!(c(&[("image/png", "x")]).kind(), Some(Kind::Image));
        assert_eq!(c(&[(URI_LIST, "file:///a\r\n"), (TEXT, "/a")]).kind(), Some(Kind::Files));
        assert_eq!(c(&[]).kind(), None);
    }
    #[test]
    fn cut_is_never_replayed() {
        let p = c(&[(GNOME_FILES, "cut\nfile:///a")]).for_paste();
        assert_eq!(p.get(GNOME_FILES), Some(&b"copy\nfile:///a"[..]));
    }
    #[test]
    fn plain_text_forms() {
        assert_eq!(c(&[(URI_LIST, "file:///home/a/b%C3%A1o.pdf\r\n")]).plain_text().as_deref(), Some("/home/a/báo.pdf"));
        assert_eq!(c(&[(URI_LIST, "# c\r\nfile:///a\r\nfile:///b\r\n")]).plain_text().as_deref(), Some("/a\n/b"));
        assert_eq!(c(&[("image/png", "x")]).plain_text(), None);
        assert_eq!(c(&[("text/html", "<p>a &amp; b</p><p>c</p>")]).plain_text().as_deref(), Some("a & b\nc"));
    }
    #[test]
    fn formats_to_read() {
        assert_eq!(wanted_formats(&v(&["image/jpeg", "image/png"])), v(&["image/png"]));
        assert_eq!(wanted_formats(&v(&["image/webp"])), v(&["image/webp"]));
        assert_eq!(wanted_formats(&v(&["UTF8_STRING"])), v(&["UTF8_STRING"]));
        assert_eq!(wanted_formats(&v(&["text/plain", "text/plain;charset=utf-8", "text/html", "x/y"])), v(&[TEXT, "text/html"]));
        assert!(wanted_formats(&v(&["x/y"])).is_empty());
    }
    #[test]
    fn hash_follows_the_main_format() {
        assert_eq!(text("a").hash(), c(&[("UTF8_STRING", "a")]).hash());
        assert_ne!(text("a").hash(), text("b").hash());
        assert_ne!(text("a").hash(), c(&[("image/png", "a")]).hash());
        // Same words, different formatting: the formatted copy must not be lost.
        assert_ne!(text("a").hash(), c(&[("text/html", "<b>a</b>"), (TEXT, "a")]).hash());
    }
}
