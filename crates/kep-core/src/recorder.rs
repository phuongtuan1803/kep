//! Decides what to read from the clipboard and what becomes a history item.
//!
//! GNOME announces the previous content again around the next copy and when its source closes, and drops marker
//! formats while doing so. Without the rules here, a password skipped once would be recorded the second time.

use crate::content::{Content, OWN, SECRET, format_key, wanted_formats};
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher, RandomState};

#[derive(Clone, Debug)]
pub struct Announcement {
    pub serial: u64, pub formats: Vec<String>, pub source_app: Option<String>,
    /// GNOME Shell holds this content, not a program. True for every repeat, but also for its own screenshots.
    pub by_shell: bool,
}

#[derive(Debug)]
pub enum Read { Done(Content), Failed, TooLarge }

#[derive(Debug)]
pub enum Outcome { Record { content: Content, source_app: Option<String> }, SkippedTooLarge }

type Prints = HashMap<String, [u8; 32]>;

/// The previous clipboard content, as keyed hashes that live only in memory.
#[derive(Default)]
struct Previous { prints: Prints, skipped_unread: bool }

enum Slot {
    Empty,
    Unknown,
    Own(Prints),
    Copy { serial: u64, skip: bool, by_shell: bool, source_app: Option<String>, read: Option<Read> },
}

pub struct Recorder {
    key: [u8; 32],
    paused: bool,
    /// Written by Kep but not announced yet.
    own: Option<Prints>,
    queue: VecDeque<Slot>,
    previous: Previous,
    after_empty: bool,
}

impl Recorder {
    pub fn new(paused: bool) -> Self {
        let mut key = [0; 32];
        // RandomState is seeded by the system; its hash of nothing is a random number.
        for part in key.chunks_mut(8) { part.copy_from_slice(&RandomState::new().build_hasher().finish().to_ne_bytes()) }
        Recorder { key, paused, own: None, queue: VecDeque::new(), previous: Previous::default(), after_empty: false }
    }

    pub fn set_paused(&mut self, paused: bool) { self.paused = paused }

    /// Returns the formats to read, in one go, for this serial. Empty means there is nothing to finish.
    pub fn announce(&mut self, a: Announcement) -> Vec<String> { self.enqueue(a, false) }

    /// Content that was on the clipboard before Kep listened. It may be a secret that has lost its marker, so it is
    /// only remembered, never recorded.
    pub fn announce_existing(&mut self, a: Announcement) -> Vec<String> { self.enqueue(a, true) }

    fn enqueue(&mut self, a: Announcement, existing: bool) -> Vec<String> {
        let offers = |m: &str| a.formats.iter().any(|f| f == m);
        let wanted = if offers(OWN) { vec![] } else { wanted_formats(&a.formats) };
        if a.formats.is_empty() {
            self.queue.push_back(Slot::Empty);
        } else if !wanted.is_empty() {
            // Skipped content is still read, so that its repeat can be recognised.
            let skip = existing || self.paused || offers(SECRET);
            self.queue.push_back(Slot::Copy { serial: a.serial, skip, by_shell: a.by_shell, source_app: a.source_app, read: None });
        } else if !offers(OWN) {
            self.queue.push_back(Slot::Unknown);
        } else if let Some(prints) = self.own.take() {
            self.queue.push_back(Slot::Own(prints));
        }
        let outcomes = self.drain();
        debug_assert!(outcomes.is_empty(), "only a finished read can produce an outcome");
        wanted
    }

    /// Outcomes come in the order of the announcements, whatever order the reads end in.
    pub fn finish(&mut self, serial: u64, result: Read) -> Vec<Outcome> {
        for slot in &mut self.queue {
            if let Slot::Copy { serial: s, read, .. } = slot && *s == serial && read.is_none() {
                *read = Some(result);
                break;
            }
        }
        self.drain()
    }

    /// Call this before Kep itself puts content on the clipboard.
    pub fn own_write(&mut self, content: &Content) {
        // It counts from the moment GNOME announces it. Until then, repeats of the earlier content can still arrive.
        self.own = Some(self.prints(content));
    }

    fn drain(&mut self) -> Vec<Outcome> {
        let mut out = vec![];
        while let Some(slot) = self.queue.pop_front() {
            match slot {
                Slot::Copy { read: None, .. } => { self.queue.push_front(slot); break }
                Slot::Empty => self.after_empty = true,
                Slot::Unknown => { self.previous = Previous::default(); self.after_empty = false }
                Slot::Own(prints) => { self.previous = Previous { prints, skipped_unread: false }; self.after_empty = false }
                Slot::Copy { skip, by_shell, source_app, read: Some(read), .. } =>
                    out.extend(self.settle(skip, by_shell, source_app, read)),
            }
        }
        out
    }

    fn settle(&mut self, skip: bool, by_shell: bool, source_app: Option<String>, read: Read) -> Option<Outcome> {
        let after_empty = std::mem::take(&mut self.after_empty) && by_shell;
        let restored_unread = after_empty && self.previous.skipped_unread;
        let content = match read {
            Read::Done(c) => c,
            _ if restored_unread => return None,
            // Most likely a repeat that was already replaced. It says nothing about what came before.
            Read::Failed if after_empty && !skip => return None,
            Read::Failed => { self.previous = Previous { prints: Prints::new(), skipped_unread: skip }; return None }
            Read::TooLarge => {
                self.previous = Previous { prints: Prints::new(), skipped_unread: true };
                return (!skip).then_some(Outcome::SkippedTooLarge);
            }
        };
        let prints = self.prints(&content);
        if self.is_repeat(&prints) { return None }
        self.previous = Previous { prints, skipped_unread: false };
        (!skip && !restored_unread && content.kind().is_some()).then_some(Outcome::Record { content, source_app })
    }

    /// A repeat may lack formats, but every format it shares with the previous content is the same.
    fn is_repeat(&self, new: &Prints) -> bool {
        let mut shared = new.iter().filter_map(|(m, h)| Some((h, self.previous.prints.get(m)?))).peekable();
        shared.peek().is_some() && shared.all(|(a, b)| a == b)
    }

    fn prints(&self, c: &Content) -> Prints {
        c.formats.iter().map(|(m, d)| (format_key(m).to_string(), *blake3::keyed_hash(&self.key, d).as_bytes())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{HTML, OWN, SECRET, TEXT};

    /// Drives the recorder the way the service does, with every read answered at once.
    struct Drive { r: Recorder, serial: u64, got: Vec<String> }
    fn text(t: &str) -> Content { Content { formats: vec![(TEXT.into(), t.into())] } }
    fn html(h: &str, t: &str) -> Content { Content { formats: vec![(HTML.into(), h.into()), (TEXT.into(), t.into())] } }

    impl Drive {
        fn new() -> Self { Drive { r: Recorder::new(false), serial: 0, got: vec![] } }
        fn announce(&mut self, formats: &[&str]) -> u64 { self.announce_as(formats, true) }
        fn announce_from_program(&mut self, formats: &[&str]) -> u64 { self.announce_as(formats, false) }
        fn announce_as(&mut self, formats: &[&str], by_shell: bool) -> u64 {
            self.serial += 1;
            let formats = formats.iter().map(|s| s.to_string()).collect();
            self.r.announce(Announcement { serial: self.serial, formats, source_app: None, by_shell });
            self.serial
        }
        fn finish(&mut self, serial: u64, read: Read) {
            for o in self.r.finish(serial, read) {
                self.got.push(match o {
                    Outcome::Record { content, .. } => content.plain_text().unwrap(),
                    Outcome::SkippedTooLarge => "TOO LARGE".into(),
                });
            }
        }
        fn copy(&mut self, t: &str) { let s = self.announce(&[TEXT]); self.finish(s, Read::Done(text(t))) }
        fn secret(&mut self, t: &str) { let s = self.announce(&[SECRET, TEXT]); self.finish(s, Read::Done(text(t))) }
        fn empty(&mut self) { self.announce(&[]); }
    }

    #[test]
    fn repeats_are_ignored() {
        let mut d = Drive::new();
        d.copy("A"); d.empty(); d.copy("A"); d.copy("B");
        assert_eq!(d.got, ["A", "B"]);
    }
    #[test]
    fn a_secret_does_not_come_back_without_its_marker() {
        let mut d = Drive::new();
        d.secret("X"); d.empty(); d.copy("X"); d.copy("B");
        assert_eq!(d.got, ["B"]);
    }
    #[test]
    fn a_late_repeat_does_not_hide_a_secret() {
        let mut d = Drive::new();
        d.copy("A"); d.empty();
        let a = d.announce(&[TEXT]);
        let x = d.announce(&[SECRET, TEXT]);
        d.finish(x, Read::Done(text("X")));
        d.finish(a, Read::Done(text("A")));
        d.empty(); d.copy("X");
        assert_eq!(d.got, ["A"]);
    }
    #[test]
    fn an_unreadable_secret_blocks_its_restored_copy() {
        let mut d = Drive::new();
        let x = d.announce(&[SECRET, TEXT]);
        d.finish(x, Read::Failed);
        d.empty(); d.copy("X");
        assert!(d.got.is_empty());
        d.copy("B");
        assert_eq!(d.got, ["B"]);
    }
    #[test]
    fn an_unreadable_secret_does_not_block_a_later_real_copy() {
        let mut d = Drive::new();
        let x = d.announce(&[SECRET, TEXT]);
        d.finish(x, Read::Failed);
        d.copy("B");
        assert_eq!(d.got, ["B"]);
    }
    #[test]
    fn a_stale_repeat_does_not_make_kep_forget_a_secret() {
        let mut d = Drive::new();
        d.secret("X"); d.empty();
        let repeat = d.announce(&[TEXT]);
        d.finish(repeat, Read::Failed);
        d.empty(); d.copy("X");
        assert!(d.got.is_empty());
    }
    #[test]
    fn a_new_copy_right_after_an_unread_secret_is_recorded() {
        let mut d = Drive::new();
        let s = d.announce(&[TEXT, SECRET]);
        d.empty();
        let n = d.announce_from_program(&[TEXT]);
        d.finish(s, Read::Failed);
        d.finish(n, Read::Done(text("new")));
        assert_eq!(d.got.len(), 1);
    }
    #[test]
    fn what_was_there_before_kep_is_known_but_not_recorded() {
        let mut d = Drive::new();
        let a = Announcement { serial: 900, formats: vec![TEXT.into()], source_app: None, by_shell: true };
        assert_eq!(d.r.announce_existing(a), [TEXT]);
        assert!(d.r.finish(900, Read::Done(Content { formats: vec![(TEXT.into(), b"old".to_vec())] })).is_empty());
        d.empty(); d.copy("old"); d.copy("new");
        assert_eq!(d.got.len(), 1);
    }
    #[test]
    fn short_lived_programs_are_not_lost() {
        let mut d = Drive::new();
        let a = d.announce(&[TEXT]);
        d.finish(a, Read::Failed);
        d.empty(); d.copy("A");
        assert_eq!(d.got, ["A"]);
    }
    #[test]
    fn copies_made_while_paused_stay_out() {
        let mut d = Drive::new();
        d.r.set_paused(true);
        d.copy("A");
        d.r.set_paused(false);
        d.empty(); d.copy("A"); d.copy("B");
        assert_eq!(d.got, ["B"]);
    }
    #[test]
    fn pausing_counts_from_the_copy_not_from_the_end_of_its_read() {
        let mut d = Drive::new();
        let a = d.announce(&[TEXT]);
        d.r.set_paused(true);
        d.finish(a, Read::Done(text("A")));
        assert_eq!(d.got, ["A"]);
    }
    #[test]
    fn own_writes_are_not_new() {
        let mut d = Drive::new();
        d.r.own_write(&text("A"));
        assert!(d.r.announce(Announcement { serial: 90, formats: vec![TEXT.into(), OWN.into()], source_app: None, by_shell: true }).is_empty());
        d.empty(); d.copy("A");
        assert!(d.got.is_empty());
    }
    #[test]
    fn a_secret_restored_while_kep_takes_the_clipboard_stays_out() {
        let mut d = Drive::new();
        d.secret("hunter2");
        // The user picks an item. GNOME first gives the lost secret back, without its marker.
        d.r.own_write(&text("picked"));
        d.empty(); d.copy("hunter2");
        d.announce(&[OWN, TEXT]);
        d.empty(); d.copy("picked");
        assert!(d.got.is_empty(), "{:?}", d.got);
    }
    #[test]
    fn a_pick_that_never_reaches_the_clipboard_does_not_hide_a_secret() {
        let mut d = Drive::new();
        d.secret("hunter2");
        d.r.own_write(&text("picked"));
        d.empty(); d.copy("hunter2");
        assert!(d.got.is_empty(), "{:?}", d.got);
        let s = d.announce_from_program(&[TEXT]); d.finish(s, Read::Done(text("next")));
        assert_eq!(d.got, ["next"]);
    }
    #[test]
    fn a_repeat_with_fewer_formats_is_still_a_repeat() {
        let mut d = Drive::new();
        let s = d.announce(&[HTML, TEXT]);
        d.finish(s, Read::Done(html("<b>A</b>", "A")));
        d.empty(); d.copy("A");
        assert_eq!(d.got, ["A"]);
    }
    #[test]
    fn copying_something_again_later_is_recorded() {
        let mut d = Drive::new();
        d.copy("A"); d.copy("B"); d.copy("A");
        assert_eq!(d.got, ["A", "B", "A"]);
    }
    #[test]
    fn outcomes_keep_the_order_of_the_copies() {
        let mut d = Drive::new();
        let (a, b) = (d.announce(&[TEXT]), d.announce(&[TEXT]));
        d.finish(b, Read::Done(text("B")));
        assert!(d.got.is_empty());
        d.finish(a, Read::Done(text("A")));
        assert_eq!(d.got, ["A", "B"]);
    }
    #[test]
    fn too_large_is_reported_once_and_not_for_secrets() {
        let mut d = Drive::new();
        let s = d.announce(&[TEXT]);
        d.finish(s, Read::TooLarge);
        d.empty(); let s = d.announce(&[TEXT]); d.finish(s, Read::TooLarge);
        let s = d.announce(&[SECRET, TEXT]); d.finish(s, Read::TooLarge);
        assert_eq!(d.got, ["TOO LARGE"]);
    }
    #[test]
    fn unknown_formats_need_no_read_and_do_not_block_the_queue() {
        let mut d = Drive::new();
        assert!(d.r.announce(Announcement { serial: 50, formats: vec!["x/y".into()], source_app: None, by_shell: true }).is_empty());
        d.copy("A");
        assert_eq!(d.got, ["A"]);
    }
}
