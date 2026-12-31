//! The history on disk: one SQLite database, large formats as files named by hash, and thumbnails.

use crate::content::{Content, Kind};
use crate::search::MAX_TEXT;
use crate::thumb::make_thumbnail;
use rusqlite::{Connection, OptionalExtension, params};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const INLINE: usize = 64 * 1024;
const PREVIEW: usize = 500;
const THUMB: u32 = 480;

#[derive(Debug)]
pub enum Error { Io(std::io::Error), Db(rusqlite::Error), Newer(u32), Empty }
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Db(e) => write!(f, "{e}"),
            Error::Newer(v) => write!(f, "the history was written by a newer version (format {v})"),
            Error::Empty => write!(f, "nothing to store"),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error { fn from(e: std::io::Error) -> Self { Error::Io(e) } }
impl From<rusqlite::Error> for Error { fn from(e: rusqlite::Error) -> Self { Error::Db(e) } }
impl Error {
    pub fn is_disk_full(&self) -> bool {
        match self {
            Error::Io(e) => e.kind() == std::io::ErrorKind::StorageFull,
            Error::Db(e) => e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull),
            _ => false,
        }
    }
    fn is_corrupt(&self) -> bool {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        matches!(self, Error::Db(e) if matches!(e.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase)))
    }
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: i64, pub kind: Kind, pub preview: String, pub size: u64, pub used_at: i64, pub pinned: bool,
    pub source_app: Option<String>, pub width: u32, pub height: u32,
    /// Higher means used more recently.
    pub seq: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits { pub items: usize, pub total: u64, pub one: u64 }
impl Default for Limits {
    fn default() -> Self { Limits { items: 5_000, total: 1 << 30, one: 50 << 20 } }
}

pub enum Opened { Fine(Store), Recovered { store: Store, moved_to: PathBuf } }

pub struct Store { db: Connection, dir: PathBuf, limits: Limits }

impl Store {
    /// A database that cannot be read is moved aside together with its files, never deleted.
    pub fn open(dir: &Path, limits: Limits) -> Result<Opened> {
        match Self::open_in(dir, limits) {
            Err(e) if e.is_corrupt() => {
                let stamp = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis());
                let moved_to = dir.join(format!("damaged-{stamp}"));
                make_dir(&moved_to)?;
                for name in ["history.db", "history.db-wal", "history.db-shm", "files", "thumbs"] {
                    if dir.join(name).exists() { fs::rename(dir.join(name), moved_to.join(name))? }
                }
                Ok(Opened::Recovered { store: Self::open_in(dir, limits)?, moved_to })
            }
            other => other.map(Opened::Fine),
        }
    }

    fn open_in(dir: &Path, limits: Limits) -> Result<Store> {
        for d in [dir.to_path_buf(), dir.join("files"), dir.join("thumbs")] { make_dir(&d)? }
        let path = dir.join("history.db");
        // Created first, so that SQLite gives its side files the same private mode.
        fs::OpenOptions::new().append(true).create(true).mode(0o600).open(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        let mut db = Connection::open(&path)?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        db.pragma_update(None, "secure_delete", true)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        let version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > VERSION { return Err(Error::Newer(version)) }
        if version == 0 {
            let tx = db.transaction()?;
            tx.execute_batch("
                CREATE TABLE items(id INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, kind INTEGER NOT NULL,
                    preview TEXT NOT NULL, search TEXT, source TEXT, size INTEGER NOT NULL, used_at INTEGER NOT NULL,
                    seq INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, deleted INTEGER NOT NULL DEFAULT 0,
                    width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0);
                CREATE INDEX items_seq ON items(seq);
                CREATE TABLE formats(item INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE, position INTEGER NOT NULL,
                    mime TEXT NOT NULL, data BLOB, file TEXT, PRIMARY KEY(item, position)) WITHOUT ROWID;
                CREATE INDEX formats_file ON formats(file) WHERE file IS NOT NULL;")?;
            tx.pragma_update(None, "user_version", VERSION)?;
            tx.commit()?;
        }
        let mut store = Store { db, dir: dir.to_path_buf(), limits };
        store.purge()?;
        Ok(store)
    }

    /// Adds the content, or moves it to the top when it is already there. `now` is only shown, never sorted by.
    pub fn add(&mut self, c: &Content, source_app: Option<&str>, now: i64) -> Result<i64> {
        let (kind, hash) = (c.kind().ok_or(Error::Empty)?, c.hash());
        let known = self.db.query_row("SELECT id FROM items WHERE hash=?", [&hash[..]], |r| r.get(0)).optional()?;
        if let Some(id) = known {
            self.touch(id, now)?;
            return Ok(id);
        }
        let thumb = if kind == Kind::Image { c.image().and_then(|(_, d)| make_thumbnail(d, THUMB).ok()) } else { None };
        let (w, h) = thumb.as_ref().map_or((0, 0), |t| (t.1, t.2));
        let full = c.plain_text().unwrap_or_default();
        let preview: String = full.trim().chars().take(PREVIEW).collect();
        // Kept only when the preview is not already the whole text.
        let search = (full.trim().len() > preview.len()).then(|| &full[..full.floor_char_boundary(MAX_TEXT)]);
        let size: usize = c.formats.iter().map(|(_, d)| d.len()).sum();
        let mut rows = vec![];
        for (mime, data) in &c.formats {
            let file = (data.len() > INLINE).then(|| blake3::hash(data).to_hex().to_string());
            if let Some(name) = &file { write_private(&self.dir.join("files").join(name), data)? }
            rows.push((mime, if file.is_none() { Some(data) } else { None }, file));
        }
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO items(hash,kind,preview,search,source,size,used_at,seq,width,height)
                    VALUES(?,?,?,?,?,?,?,(SELECT IFNULL(MAX(seq),0)+1 FROM items),?,?)",
            params![&hash[..], kind as u8, preview, search, source_app, size as i64, now, w, h])?;
        let id = tx.last_insert_rowid();
        for (i, (mime, data, file)) in rows.iter().enumerate() {
            tx.execute("INSERT INTO formats VALUES(?,?,?,?,?)", params![id, i as i64, mime, data, file])?;
        }
        tx.commit()?;
        if let Some((png, ..)) = thumb { write_private(&thumbnail_path(&self.dir, id), &png)? }
        self.enforce_limits(id)?;
        Ok(id)
    }

    /// Pinned first, then the most recently used.
    pub fn items(&self) -> Result<Vec<Item>> {
        let mut q = self.db.prepare_cached("SELECT id,kind,preview,size,used_at,pinned,source,width,height,seq FROM items
                                            WHERE deleted=0 ORDER BY pinned DESC, seq DESC")?;
        let rows = q.query_map([], |r| Ok(Item {
            id: r.get(0)?, kind: Kind::from_number(r.get(1)?), preview: r.get(2)?, size: r.get::<_, i64>(3)? as u64,
            used_at: r.get(4)?, pinned: r.get(5)?, source_app: r.get(6)?, width: r.get(7)?, height: r.get(8)?, seq: r.get(9)?,
        }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What to search in, for every item.
    pub fn texts(&self) -> Result<Vec<(i64, String)>> {
        let mut q = self.db.prepare("SELECT id, IFNULL(search, preview) FROM items WHERE deleted=0")?;
        Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn content(&self, id: i64) -> Result<Content> {
        let mut q = self.db.prepare_cached("SELECT mime,data,file FROM formats WHERE item=? ORDER BY position")?;
        let rows: Vec<(String, Option<Vec<u8>>, Option<String>)> =
            q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
        if rows.is_empty() { return Err(rusqlite::Error::QueryReturnedNoRows.into()) }
        let mut formats = vec![];
        for (mime, data, file) in rows {
            let data = match (data, file) {
                (Some(d), _) => d,
                (None, Some(f)) => fs::read(self.dir.join("files").join(f))?,
                (None, None) => vec![],
            };
            formats.push((mime, data));
        }
        Ok(Content { formats })
    }

    pub fn thumbnail(&self, id: i64) -> Option<PathBuf> { Some(thumbnail_path(&self.dir, id)).filter(|p| p.exists()) }

    pub fn touch(&mut self, id: i64, now: i64) -> Result<()> {
        self.db.execute("UPDATE items SET used_at=?, deleted=0, seq=(SELECT MAX(seq)+1 FROM items) WHERE id=?", [now, id])?;
        Ok(())
    }

    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> Result<()> {
        self.db.execute("UPDATE items SET pinned=? WHERE id=?", params![pinned, id])?;
        Ok(())
    }

    /// Hides the item. `purge` removes it for good.
    pub fn delete(&mut self, id: i64) -> Result<()> {
        self.db.execute("UPDATE items SET deleted=1 WHERE id=?", [id])?;
        Ok(())
    }

    pub fn undo_delete(&mut self, id: i64) -> Result<()> {
        self.db.execute("UPDATE items SET deleted=0 WHERE id=?", [id])?;
        Ok(())
    }

    pub fn purge(&mut self) -> Result<()> { self.remove("deleted=1") }

    pub fn clear(&mut self, keep_pinned: bool) -> Result<()> {
        self.remove(if keep_pinned { "pinned=0 OR deleted=1" } else { "1" })
    }

    pub fn set_limits(&mut self, limits: Limits) -> Result<()> { self.limits = limits; self.enforce_limits(-1) }

    /// The oldest unpinned items go first. The item just added always stays.
    fn enforce_limits(&mut self, newest: i64) -> Result<()> {
        let mut q = self.db.prepare_cached("SELECT id,size,pinned FROM items WHERE deleted=0 ORDER BY seq")?;
        let all: Vec<(i64, i64, bool)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(q);
        let (mut count, mut total) = (all.len(), all.iter().map(|a| a.1 as u64).sum::<u64>());
        let mut drop_ids = vec![];
        for (id, size, pinned) in all {
            if count <= self.limits.items && total <= self.limits.total { break }
            if pinned || id == newest { continue }
            drop_ids.push(id.to_string()); count -= 1; total -= size as u64;
        }
        if drop_ids.is_empty() { Ok(()) } else { self.remove(&format!("id IN ({})", drop_ids.join(","))) }
    }

    /// `which` is always built here, never from user input.
    fn remove(&mut self, which: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        let ids: Vec<i64> = tx.prepare(&format!("SELECT id FROM items WHERE {which}"))?
            .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        if ids.is_empty() { return Ok(()) }
        let files: Vec<String> = tx.prepare(&format!(
            "SELECT DISTINCT file FROM formats WHERE file IS NOT NULL AND item IN (SELECT id FROM items WHERE {which})"))?
            .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        tx.execute(&format!("DELETE FROM items WHERE {which}"), [])?;
        let mut unused = vec![];
        for f in files {
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM formats WHERE file=?)", [&f], |r| r.get(0))? { unused.push(f) }
        }
        tx.commit()?;
        for f in unused { remove_if_there(&self.dir.join("files").join(f))? }
        for id in ids { remove_if_there(&thumbnail_path(&self.dir, id))? }
        // Otherwise removed content would stay readable in the log file.
        self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

}

/// Where an image item's thumbnail is, if it has one.
pub fn thumbnail_path(dir: &Path, id: i64) -> PathBuf { dir.join("thumbs").join(format!("{id}.png")) }

fn make_dir(d: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(d)?;
    fs::set_permissions(d, fs::Permissions::from_mode(0o700))
}

/// Written under another name first, so a crash or a full disk never leaves half a file in place.
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension("part");
    let done = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&part)
        .and_then(|mut f| f.write_all(data)).and_then(|()| fs::rename(&part, path));
    if done.is_err() { let _ = fs::remove_file(&part); }
    done
}

fn remove_if_there(p: &Path) -> std::io::Result<()> {
    match fs::remove_file(p) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e), _ => Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_smaller_limit_removes_the_oldest_at_once_but_not_pinned_ones() {
        let d = tempfile::tempdir().unwrap();
        let mut s = open(d.path(), Limits::default());
        let ids: Vec<i64> = (0..5).map(|n| s.add(&text(&format!("t{n}")), None, n).unwrap()).collect();
        s.set_pinned(ids[0], true).unwrap();
        s.set_limits(Limits { items: 2, ..Limits::default() }).unwrap();
        let left: Vec<i64> = s.items().unwrap().iter().map(|i| i.id).collect();
        assert_eq!(left, [ids[0], ids[4]]);
    }
    use crate::content::{HTML, TEXT};
    use crate::thumb::tests::png;
    use std::os::unix::fs::PermissionsExt;

    fn text(t: &str) -> Content { Content { formats: vec![(TEXT.into(), t.into())] } }
    fn img(d: Vec<u8>) -> Content { Content { formats: vec![("image/png".into(), d)] } }
    fn open(dir: &Path, limits: Limits) -> Store {
        match Store::open(dir, limits).unwrap() { Opened::Fine(s) => s, Opened::Recovered { .. } => panic!("recovered") }
    }
    fn fresh(limits: Limits) -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = open(&d.path().join("kep"), limits);
        (d, s)
    }
    fn names(s: &Store) -> Vec<String> { s.items().unwrap().into_iter().map(|i| i.preview).collect() }
    fn files(d: &Path) -> usize {
        ["files", "thumbs"].iter().map(|n| std::fs::read_dir(d.join("kep").join(n)).unwrap().count()).sum()
    }

    #[test]
    fn the_same_content_moves_up_instead_of_repeating() {
        let (_d, mut s) = fresh(Limits::default());
        let a = s.add(&text("a"), Some("app"), 1).unwrap();
        s.add(&text("b"), None, 2).unwrap();
        assert_eq!(s.add(&text("a"), None, 3).unwrap(), a);
        assert_eq!(names(&s), ["a", "b"]);
        assert_eq!(s.items().unwrap()[0].used_at, 3);
    }
    #[test]
    fn everything_survives_a_restart() {
        let (d, mut s) = fresh(Limits::default());
        let big = Content { formats: vec![(HTML.into(), vec![b'x'; 200_000]), (TEXT.into(), b"big".to_vec())] };
        let id = s.add(&big, Some("app"), 1).unwrap();
        s.set_pinned(id, true).unwrap();
        drop(s);
        let s = open(&d.path().join("kep"), Limits::default());
        assert_eq!(s.content(id).unwrap(), big);
        let i = &s.items().unwrap()[0];
        assert!(i.pinned && i.source_app.as_deref() == Some("app") && i.size == 200_003);
    }
    #[test]
    fn a_clock_set_back_does_not_reorder() {
        let (_d, mut s) = fresh(Limits::default());
        s.add(&text("a"), None, 100).unwrap(); s.add(&text("b"), None, 50).unwrap();
        assert_eq!(names(&s), ["b", "a"]);
    }
    #[test]
    fn the_item_limit_drops_the_oldest_but_never_pinned() {
        let (_d, mut s) = fresh(Limits { items: 3, ..Limits::default() });
        let a = s.add(&text("a"), None, 1).unwrap(); s.set_pinned(a, true).unwrap();
        for (i, t) in ["b", "c", "d", "e"].iter().enumerate() { s.add(&text(t), None, i as i64).unwrap(); }
        assert_eq!(names(&s), ["a", "e", "d"]);
    }
    #[test]
    fn the_newest_item_stays_even_when_pinned_items_fill_the_limit() {
        let (_d, mut s) = fresh(Limits { items: 1, ..Limits::default() });
        let a = s.add(&text("a"), None, 1).unwrap(); s.set_pinned(a, true).unwrap();
        s.add(&text("b"), None, 2).unwrap(); s.add(&text("c"), None, 3).unwrap();
        assert_eq!(names(&s), ["a", "c"]);
    }
    #[test]
    fn the_size_limit_counts_every_format() {
        let (d, mut s) = fresh(Limits { total: 250_000, ..Limits::default() });
        for c in ["a", "b", "c"] { s.add(&text(&c.repeat(100_000)), None, 1).unwrap(); }
        assert_eq!(names(&s).iter().map(|n| &n[..1]).collect::<Vec<_>>(), ["c", "b"]);
        assert_eq!(files(d.path()), 2);
    }
    #[test]
    fn delete_can_be_undone_until_purged() {
        let (d, mut s) = fresh(Limits::default());
        let id = s.add(&img(png(300, 200)), None, 1).unwrap();
        s.delete(id).unwrap(); assert!(s.items().unwrap().is_empty());
        s.undo_delete(id).unwrap(); assert_eq!(s.items().unwrap().len(), 1);
        s.delete(id).unwrap(); s.purge().unwrap();
        assert!(s.content(id).is_err()); assert_eq!(files(d.path()), 0);
    }
    #[test]
    fn copying_a_deleted_item_again_brings_it_back() {
        let (_d, mut s) = fresh(Limits::default());
        let id = s.add(&text("a"), None, 1).unwrap();
        s.delete(id).unwrap(); s.add(&text("a"), None, 2).unwrap(); s.purge().unwrap();
        assert_eq!(names(&s), ["a"]);
    }
    #[test]
    fn deleted_content_is_gone_from_disk() {
        let (d, mut s) = fresh(Limits::default());
        let id = s.add(&text("NEEDLE-4711"), None, 1).unwrap();
        s.delete(id).unwrap(); s.purge().unwrap();
        for f in std::fs::read_dir(d.path().join("kep")).unwrap().flatten().filter(|f| f.path().is_file()) {
            let b = std::fs::read(f.path()).unwrap();
            assert!(!b.windows(11).any(|w| w == b"NEEDLE-4711"), "{:?}", f.path());
        }
    }
    #[test]
    fn a_file_shared_by_two_items_outlives_one_of_them() {
        let (_d, mut s) = fresh(Limits::default());
        let shared = vec![b'x'; 100_000];
        let one = |h: &str| Content { formats: vec![(HTML.into(), h.into()), (TEXT.into(), shared.clone())] };
        let (a, b) = (s.add(&one("<b>"), None, 1).unwrap(), s.add(&one("<i>"), None, 2).unwrap());
        s.delete(a).unwrap(); s.purge().unwrap();
        assert_eq!(s.content(b).unwrap(), one("<i>"));
    }
    #[test]
    fn clear_can_keep_pinned() {
        let (_d, mut s) = fresh(Limits::default());
        let a = s.add(&text("a"), None, 1).unwrap(); s.set_pinned(a, true).unwrap(); s.add(&text("b"), None, 2).unwrap();
        s.clear(true).unwrap(); assert_eq!(names(&s), ["a"]);
        s.clear(false).unwrap(); assert!(names(&s).is_empty());
    }
    #[test]
    fn only_the_user_can_read_it() {
        let (d, mut s) = fresh(Limits::default());
        s.add(&img(png(900, 900)), None, 1).unwrap(); s.add(&text(&"y".repeat(100_000)), None, 1).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let root = d.path().join("kep");
        assert_eq!(mode(&root), 0o700);
        for dir in [root.clone(), root.join("files"), root.join("thumbs")] {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                assert_eq!(mode(&f.path()), if f.path().is_dir() { 0o700 } else { 0o600 }, "{:?}", f.path());
            }
        }
    }
    #[test]
    fn a_broken_database_is_set_aside_not_deleted() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("history.db"), b"not a database, but precious".repeat(50)).unwrap();
        let Opened::Recovered { mut store, moved_to } = Store::open(d.path(), Limits::default()).unwrap() else { panic!() };
        assert!(std::fs::read(moved_to.join("history.db")).unwrap().starts_with(b"not a database"));
        store.add(&text("a"), None, 1).unwrap();
        assert_eq!(names(&store), ["a"]);
    }
    #[test]
    fn a_database_from_a_newer_version_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        drop(open(d.path(), Limits::default()));
        rusqlite::Connection::open(d.path().join("history.db")).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(Store::open(d.path(), Limits::default()), Err(Error::Newer(99))));
        assert!(d.path().join("history.db").exists());
    }
    #[test]
    fn images_get_a_thumbnail_and_broken_ones_are_kept_without() {
        let (_d, mut s) = fresh(Limits::default());
        let a = s.add(&img(png(1000, 500)), None, 1).unwrap();
        let b = s.add(&img(b"broken".to_vec()), None, 2).unwrap();
        assert!(s.thumbnail(a).is_some() && s.thumbnail(b).is_none());
        let i = s.items().unwrap();
        assert_eq!((i[1].width, i[1].height, i[0].width), (1000, 500, 0));
        assert_eq!(s.content(b).unwrap(), img(b"broken".to_vec()));
    }
    #[test]
    fn search_texts_hold_the_whole_text_up_to_a_limit() {
        let (d, mut s) = fresh(Limits::default());
        let a = s.add(&text("short"), None, 1).unwrap();
        let long = format!("{}END", "ạ".repeat(2000));
        let b = s.add(&text(&long), None, 2).unwrap();
        let c = s.add(&text(&"x".repeat(200_000)), None, 3).unwrap();
        drop(s);
        let t: std::collections::HashMap<_, _> = open(&d.path().join("kep"), Limits::default()).texts().unwrap().into_iter().collect();
        assert_eq!((&t[&a][..], &t[&b][..], t[&c].len()), ("short", &long[..], 64 * 1024));
    }
    #[test]
    fn previews_are_short() {
        let (_d, mut s) = fresh(Limits::default());
        s.add(&text(&"ạ".repeat(9000)), None, 1).unwrap();
        assert_eq!(names(&s)[0].chars().count(), 500);
    }
}
