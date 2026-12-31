//! Search that ignores case and accents, unless the accents were typed.

use memchr::memmem::Finder;
use std::collections::HashSet;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub(crate) const MAX_TEXT: usize = 64 * 1024;

struct Entry { id: i64, folded: String, /** Only when accents were lost by folding. */ exact: Option<String> }

#[derive(Default)]
pub struct Index { entries: Vec<Entry> }

impl Index {
    pub fn insert(&mut self, id: i64, text: &str) {
        let text = &text[..text.floor_char_boundary(MAX_TEXT)];
        let (folded, exact) = (fold(text), exact(text));
        let entry = Entry { id, exact: (exact != folded).then_some(exact), folded };
        match self.entries.iter_mut().find(|e| e.id == id) { Some(e) => *e = entry, None => self.entries.push(entry) }
    }

    pub fn remove(&mut self, id: i64) { self.entries.retain(|e| e.id != id) }

    pub fn find(&self, query: &str) -> HashSet<i64> {
        let words: Vec<(String, String)> = query.split_whitespace().map(|w| (fold(w), exact(w))).collect();
        // A word typed without accents matches the folded text; one typed with accents must match exactly.
        let tests: Vec<(bool, Finder)> = words.iter()
            .map(|(f, e)| if f == e { (false, Finder::new(f)) } else { (true, Finder::new(e)) }).collect();
        self.entries.iter().filter(|e| tests.iter().all(|(accents, finder)| {
            let text = if *accents { e.exact.as_ref() } else { Some(&e.folded) };
            text.is_some_and(|t| finder.find(t.as_bytes()).is_some())
        })).map(|e| e.id).collect()
    }
}

fn exact(s: &str) -> String { s.nfc().flat_map(char::to_lowercase).collect() }

fn fold(s: &str) -> String {
    if s.is_ascii() { return s.to_ascii_lowercase() }
    s.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).map(|c| if c == 'đ' { 'd' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn index(texts: &[&str]) -> Index {
        let mut i = Index::default();
        for (n, t) in texts.iter().enumerate() { i.insert(n as i64, t) }
        i
    }
    fn hits(texts: &[&str], q: &str) -> Vec<i64> {
        let mut v: Vec<i64> = index(texts).find(q).into_iter().collect();
        v.sort();
        v
    }

    #[test]
    fn plain_letters_find_accented_words() {
        assert_eq!(hits(&["Họp nhóm lúc 9 giờ", "khác"], "hop nhom"), [0]);
        assert_eq!(hits(&["Đường Võng Thị"], "duong"), [0]);
    }
    #[test]
    fn typed_accents_narrow_the_result() {
        let t = ["họp", "hợp", "hop"];
        assert_eq!(hits(&t, "họp"), [0]);
        assert_eq!(hits(&t, "hop"), [0, 1, 2]);
        assert_eq!(hits(&["Đá", "Da"], "đá"), [0]);
    }
    #[test]
    fn each_word_decides_for_itself_about_accents() {
        assert_eq!(hits(&["họp nhóm", "hợp nhóm"], "họp nhom"), [0]);
    }
    #[test]
    fn composed_and_decomposed_text_are_the_same() {
        let decomposed = "ho\u{323}p nho\u{301}m";
        assert_eq!(hits(&[decomposed], "họp"), [0]);
        assert_eq!(hits(&["họp nhóm"], decomposed), [0]);
    }
    #[test]
    fn all_words_in_any_order() {
        let t = ["cargo build --release", "cargo test"];
        assert_eq!(hits(&t, "release cargo"), [0]);
        assert_eq!(hits(&t, "CARGO"), [0, 1]);
        assert!(hits(&t, "cargo xyz").is_empty());
    }
    #[test]
    fn nothing_typed_finds_everything() { assert_eq!(hits(&["a", "b"], "  "), [0, 1]) }
    #[test]
    fn removed_and_replaced_items() {
        let mut i = index(&["one", "two"]);
        i.remove(0);
        i.insert(1, "three");
        assert!(i.find("one").is_empty() && i.find("two").is_empty());
        assert_eq!(i.find("three").len(), 1);
    }
    #[test]
    fn long_text_is_cut_at_a_letter() {
        let i = index(&[&format!("{}END", "ộ".repeat(100_000))]);
        assert!(i.find("END").is_empty() && i.find("ộộ").len() == 1);
    }

    /// Run with: cargo test --release -p kep-core -- --ignored --nocapture speed
    #[test]
    #[ignore]
    fn speed() {
        let mut i = Index::default();
        for n in 0..10_000 {
            i.insert(n, &format!("Mục mẫu số {n}: cargo build --release, họp nhóm lúc 9 giờ sáng ").repeat(3));
        }
        for n in 10_000..10_100 { i.insert(n, &"lorem ipsum dolor ".repeat(4000)) }
        for q in ["cargo", "hop nhom", "họp nhóm", "9999", "không có"] {
            let mut ms: Vec<f64> = (0..200).map(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(i.find(q));
                t.elapsed().as_secs_f64() * 1e3
            }).collect();
            ms.sort_by(f64::total_cmp);
            println!("{q:10} median {:.2} ms, p95 {:.2} ms", ms[100], ms[190]);
            assert!(ms[190] < 10.0);
        }
    }
}
