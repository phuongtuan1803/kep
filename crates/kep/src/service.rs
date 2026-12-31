//! The running history: records copies, keeps the list and the search index, and knows what is wrong.

use crate::i18n::tr;
use crate::ids::*;
use crate::link::{Event, PasteResult, Presence, ShellLink};
use gtk::{gio, glib, prelude::*};
use kep_core::content::Content;
use kep_core::recorder::{Outcome, Recorder};
use kep_core::search::Index;
use kep_core::store::{self, Error, Item, Limits, Opened, Result, Store};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::mpsc;
use std::time::Duration;

const UNDO: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq)]
pub enum Health {
    Ok, Paused, ExtensionMissing, ExtensionOff, Unsupported, WrongVersion { app: u32, ext: u32 }, DiskFull,
    /// The history cannot be opened. The text says why.
    StoreFailed(String),
}

type Texts = Vec<(i64, String)>;
/// Returns the search texts of items that are new in the list.
type Change = Box<dyn FnOnce(&mut Store) -> Result<Texts> + Send>;
enum Job { Change(Change), Look(Box<dyn FnOnce(&Store) + Send>) }
enum Update { Ready { index: Index, items: Vec<Item>, moved_to: Option<PathBuf> }, Changed(Result<(Texts, Vec<Item>)>), Unusable(Error) }

pub struct Service {
    link: Rc<ShellLink>,
    jobs: mpsc::Sender<Job>,
    limits: Limits,
    recorder: RefCell<Recorder>,
    items: RefCell<Rc<Vec<Item>>>,
    index: RefCell<Index>,
    presence: RefCell<Presence>,
    trouble: RefCell<Option<Health>>,
    paused: Cell<bool>,
    skipped_too_large: Cell<bool>,
    last_notice: Cell<&'static str>,
    moved_to: RefCell<Option<PathBuf>>,
    pending_deletes: RefCell<HashMap<i64, glib::SourceId>>,
    listeners: RefCell<Vec<Rc<dyn Fn()>>>,
    show: RefCell<Option<Rc<dyn Fn(i64)>>>,
}

impl Service {
    pub fn start(bus: &gio::DBusConnection, limits: Limits) -> Rc<Service> {
        let (jobs, updates) = start_worker(data_dir(), limits);
        let service = Rc::new_cyclic(|me: &Weak<Service>| {
            let me = me.clone();
            Service {
                link: ShellLink::new(bus, move |e| if let Some(s) = me.upgrade() { s.on_event(e) }),
                jobs, limits,
                recorder: RefCell::new(Recorder::new(false)),
                items: RefCell::default(), index: RefCell::default(),
                presence: RefCell::new(Presence::Off), trouble: RefCell::default(),
                paused: Cell::new(false), skipped_too_large: Cell::new(false), last_notice: Cell::new(""), moved_to: RefCell::default(),
                pending_deletes: RefCell::default(), listeners: RefCell::default(), show: RefCell::default(),
            }
        });
        let me = Rc::downgrade(&service);
        glib::spawn_future_local(async move {
            while let Ok(u) = updates.recv().await { let Some(s) = me.upgrade() else { break }; s.on_update(u) }
        });
        service
    }

    /// Pinned items first, then the most recently used.
    pub fn snapshot(&self) -> Rc<Vec<Item>> { self.items.borrow().clone() }
    pub fn find(&self, query: &str) -> HashSet<i64> { self.index.borrow().find(query) }
    pub fn on_change(&self, f: impl Fn() + 'static) { self.listeners.borrow_mut().push(Rc::new(f)) }
    pub fn on_show(&self, f: impl Fn(i64) + 'static) { self.show.replace(Some(Rc::new(f))); }
    /// True once after a copy was left out for its size.
    pub fn take_skipped_too_large(&self) -> bool { self.skipped_too_large.take() }
    /// Where a damaged history was put aside, told once.
    pub fn take_moved_to(&self) -> Option<PathBuf> { self.moved_to.take() }

    pub fn health(&self) -> Health {
        let app = SHELL_VERSION;
        if let Some(h @ Health::StoreFailed(_)) = &*self.trouble.borrow() { return h.clone() }
        match *self.presence.borrow() {
            Presence::Missing => return Health::ExtensionMissing,
            Presence::Off => return Health::ExtensionOff,
            Presence::Unsupported => return Health::Unsupported,
            Presence::WrongVersion(ext) => return Health::WrongVersion { app, ext },
            Presence::Here => {}
        }
        if let Some(h) = &*self.trouble.borrow() { return h.clone() }
        if self.paused.get() { Health::Paused } else { Health::Ok }
    }

    pub fn is_paused(&self) -> bool { self.paused.get() }

    pub fn set_paused(&self, paused: bool) {
        self.paused.set(paused);
        self.recorder.borrow_mut().set_paused(paused);
        self.changed();
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) { self.submit(move |s| s.set_pinned(id, pinned).map(|()| vec![])) }

    /// The item is gone from the list at once, and from the disk when the time to undo has passed.
    pub fn delete(self: &Rc<Self>, id: i64) {
        self.submit(move |s| s.delete(id).map(|()| vec![]));
        let me = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(UNDO, move || if let Some(s) = me.upgrade() {
            s.pending_deletes.borrow_mut().remove(&id);
            if s.pending_deletes.borrow().is_empty() { s.submit(|s| s.purge().map(|()| vec![])) }
        });
        if let Some(old) = self.pending_deletes.borrow_mut().insert(id, timer) { old.remove() }
    }

    pub fn undo_delete(&self, id: i64) {
        if let Some(timer) = self.pending_deletes.borrow_mut().remove(&id) { timer.remove() }
        self.submit(move |s| { s.undo_delete(id)?; Ok(search_text(&s.content(id)?).map(|t| (id, t)).into_iter().collect()) });
    }

    /// Tells the user when Kep is on but GNOME does not let it record. Without the extension there is no shortcut
    /// either, so nobody would look into the history and see it there.
    pub async fn warn_if_not_recording(&self) {
        if *self.presence.borrow() == Presence::Here { return }
        let why = self.link.why_absent().await;
        if *self.presence.borrow() == Presence::Here { return }
        self.presence.replace(why);
        self.changed();
        let health = self.health();
        // Off is also what a locked screen looks like.
        if !matches!(health, Health::ExtensionMissing | Health::Unsupported | Health::WrongVersion { .. }) { return }
        self.last_notice.set("not-recording");
        notify("recording", tr("Kep is not recording"), &crate::ui::popup::problem(&health).unwrap_or_default());
    }

    pub fn set_limits(&self, limits: Limits) { self.submit(move |s| s.set_limits(limits).map(|()| vec![])) }

    pub fn clear(&self, keep_pinned: bool) { self.submit(move |s| s.clear(keep_pinned).map(|()| vec![])) }

    /// The item moves to the top of its column.
    pub fn touch(&self, id: i64) { self.submit(move |s| s.touch(id, glib::real_time() / 1_000_000).map(|()| vec![])) }

    pub async fn content(&self, id: i64) -> Option<Content> {
        let (tx, rx) = async_channel::bounded(1);
        self.jobs.send(Job::Look(Box::new(move |s| { let _ = tx.send_blocking(s.content(id).ok()); }))).ok()?;
        rx.recv().await.ok()?
    }

    pub fn thumbnail_path(&self, id: i64) -> PathBuf { store::thumbnail_path(&data_dir(), id) }

    /// Kep is about to put this on the clipboard itself.
    pub fn own_write(&self, content: &Content) { self.recorder.borrow_mut().own_write(content) }

    /// Pastes what is on the clipboard, or tells the user to do it.
    pub async fn paste(&self) {
        let result = self.link.paste().await;
        if result == PasteResult::Pasted { return }
        self.last_notice.set(match result { PasteResult::KeysHeld => "keys-held", PasteResult::NoWindow => "no-window", PasteResult::NotTaken => "not-taken", _ => "no-extension" });
        let (title, body) = if result == PasteResult::NotTaken { (tr("Nothing was pasted"), tr("The item could not be put on the clipboard. Open the history and pick it again.")) }
            else { (tr("Ready to paste"), tr("The item is on the clipboard. Press Ctrl+V where you want it.")) };
        notify("paste", title, body);
    }
    pub fn last_notice(&self) -> &'static str { self.last_notice.get() }

    /// Lets shortcuts that GNOME uses reach our window, for ten seconds at most.
    pub async fn capture_shortcuts(&self, on: bool) { self.link.capture(on).await }

    pub async fn window_ready(&self) { self.link.window_ready().await }

    fn on_event(self: &Rc<Self>, e: Event) {
        match e {
            Event::Copied(a) => { let formats = self.recorder.borrow_mut().announce(a.clone()); self.read(a.serial, formats) }
            Event::AlreadyThere(a) => { let formats = self.recorder.borrow_mut().announce_existing(a.clone()); self.read(a.serial, formats) }
            Event::Show { requested_us } => { let f = self.show.borrow().clone(); if let Some(f) = f { f(requested_us) } }
            Event::Presence(p) => { self.presence.replace(p); self.changed() }
        }
    }

    fn read(self: &Rc<Self>, serial: u64, formats: Vec<String>) {
        if formats.is_empty() { return }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let read = me.link.read(serial, formats, me.limits.one).await;
            let outcomes = me.recorder.borrow_mut().finish(serial, read);
            for o in outcomes { me.on_outcome(o) }
        });
    }

    fn on_outcome(&self, o: Outcome) {
        match o {
            Outcome::Record { content, source_app } => self.submit(move |s| {
                let id = s.add(&content, source_app.as_deref(), glib::real_time() / 1_000_000)?;
                Ok(search_text(&content).map(|t| (id, t)).into_iter().collect())
            }),
            Outcome::SkippedTooLarge => { self.skipped_too_large.set(true); self.changed() }
        }
    }

    fn submit(&self, job: impl FnOnce(&mut Store) -> Result<Texts> + Send + 'static) {
        // Fails only when the history could not be opened, which health() already says.
        let _ = self.jobs.send(Job::Change(Box::new(job)));
    }

    fn on_update(&self, u: Update) {
        match u {
            Update::Ready { index, items, moved_to } => {
                self.index.replace(index);
                self.items.replace(Rc::new(items));
                self.moved_to.replace(moved_to);
            }
            Update::Changed(Ok((texts, items))) => {
                let mut index = self.index.borrow_mut();
                let now: HashSet<i64> = items.iter().map(|i| i.id).collect();
                for old in self.items.borrow().iter().filter(|i| !now.contains(&i.id)) { index.remove(old.id) }
                for (id, text) in texts { index.insert(id, &text) }
                drop(index);
                self.items.replace(Rc::new(items));
                self.trouble.replace(None);
            }
            Update::Changed(Err(e)) => {
                eprintln!("Kep: the history could not be changed: {e}");
                self.trouble.replace(Some(if e.is_disk_full() { Health::DiskFull } else { Health::StoreFailed(e.to_string()) }));
            }
            Update::Unusable(e) => {
                eprintln!("Kep: the history could not be opened: {e}");
                self.trouble.replace(Some(if e.is_disk_full() { Health::DiskFull } else { Health::StoreFailed(e.to_string()) }));
            }
        }
        self.changed();
    }

    fn changed(&self) { let all = self.listeners.borrow().clone(); for f in all { f() } }
}

fn notify(id: &str, title: &str, body: &str) {
    let Some(app) = gio::Application::default() else { return };
    let note = gio::Notification::new(title);
    note.set_body(Some(body));
    app.send_notification(Some(id), &note);
}

fn data_dir() -> PathBuf { glib::user_data_dir().join(DATA_DIR) }

fn search_text(c: &Content) -> Option<String> { c.plain_text() }

/// All disk work happens on this one thread, in order.
fn start_worker(dir: PathBuf, limits: Limits) -> (mpsc::Sender<Job>, async_channel::Receiver<Update>) {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (tx, updates) = async_channel::unbounded();
    let work = move || {
        let open = || -> Result<_> {
            let (store, moved_to) = match Store::open(&dir, limits)? {
                Opened::Fine(s) => (s, None),
                Opened::Recovered { store, moved_to } => (store, Some(moved_to)),
            };
            let mut index = Index::default();
            for (id, text) in store.texts()? { index.insert(id, &text) }
            let items = store.items()?;
            Ok((store, Update::Ready { index, items, moved_to }))
        };
        let mut store = match open() {
            Ok((store, ready)) => { let _ = tx.send_blocking(ready); store }
            Err(e) => { let _ = tx.send_blocking(Update::Unusable(e)); return }
        };
        for job in inbox {
            let job = match job { Job::Change(c) => c, Job::Look(l) => { l(&store); continue } };
            let result = job(&mut store).and_then(|texts| Ok((texts, store.items()?)));
            if tx.send_blocking(Update::Changed(result)).is_err() { return }
        }
    };
    std::thread::Builder::new().name("store".into()).spawn(work).expect("a thread can be started");
    (jobs, updates)
}
