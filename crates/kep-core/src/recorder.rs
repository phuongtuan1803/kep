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
        fn announce(&mut self, formats: &[&str]) -> u64 {
            self.serial += 1;
            let formats = formats.iter().map(|s| s.to_string()).collect();
            self.r.announce(Announcement { serial: self.serial, formats, source_app: None });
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
        assert!(d.r.announce(Announcement { serial: 90, formats: vec![TEXT.into(), OWN.into()], source_app: None }).is_empty());
        d.empty(); d.copy("A");
        assert!(d.got.is_empty());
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
        assert!(d.r.announce(Announcement { serial: 50, formats: vec!["x/y".into()], source_app: None }).is_empty());
        d.copy("A");
        assert_eq!(d.got, ["A"]);
    }
}
