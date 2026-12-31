//! Talks to the GNOME Shell extension.

use crate::ids::*;
use gtk::{gio, glib, prelude::*};
use kep_core::content::Content;
use kep_core::recorder::{Announcement, Read};
use std::cell::{Cell, RefCell};
use std::io::{PipeReader, Read as _};
use std::rc::Rc;

/// How long a program may take to send the next piece of a copy.
const STALL: rustix::event::Timespec = rustix::event::Timespec { tv_sec: 5, tv_nsec: 0 };

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PasteResult { Pasted, NoWindow, KeysHeld, NotTaken, NoExtension }

#[derive(Clone, Debug, PartialEq)]
pub enum Presence { Here, Missing, Off, Unsupported, WrongVersion(u32) }

pub enum Event {
    Copied(Announcement),
    /// What was on the clipboard before Kep was listening.
    AlreadyThere(Announcement),
    Show { requested_us: i64 },
    Presence(Presence),
}

pub struct ShellLink { bus: gio::DBusConnection, heard: Cell<u64>, _signals: RefCell<Option<gio::SignalSubscription>> }

impl ShellLink {
    pub fn new(bus: &gio::DBusConnection, on_event: impl Fn(Event) + 'static) -> Rc<Self> {
        let link = Rc::new(ShellLink { bus: bus.clone(), heard: Cell::new(0), _signals: RefCell::default() });
        let on_event = Rc::new(on_event);
        let (weak, emit) = (Rc::downgrade(&link), on_event.clone());
        let signals = bus.subscribe_to_signal(Some(SHELL), Some(SHELL_IFACE), None, Some(SHELL_PATH), None,
            gio::DBusSignalFlags::NONE, move |s| {
                let Some(link) = weak.upgrade() else { return };
                match s.signal_name {
                    "ClipboardChanged" => if let Some(a) = announcement(s.parameters) { link.heard.set(a.serial); emit(Event::Copied(a)) },
                    "ShowRequested" => if let Some((t,)) = s.parameters.get::<(i64,)>() { emit(Event::Show { requested_us: t }) },
                    _ => {}
                }
            });
        link._signals.replace(Some(signals));
        let (l1, l2, e2) = (link.clone(), link.clone(), on_event.clone());
        // Watched for as long as the app runs.
        gio::bus_watch_name_on_connection(bus, SHELL, gio::BusNameWatcherFlags::NONE,
            move |_, _, _| { glib::spawn_future_local(greet(l1.clone(), on_event.clone())); },
            move |_, _| { glib::spawn_future_local(explain_absence(l2.clone(), e2.clone())); });
        link
    }

    /// The next window of this app is the popup, so the extension should place it.
    pub async fn window_ready(&self) { call(&self.bus, SHELL, SHELL_PATH, SHELL_IFACE, "WindowReady", None).await; }

    pub async fn capture(&self, on: bool) { call(&self.bus, SHELL, SHELL_PATH, SHELL_IFACE, "Capture", Some(&(on,).to_variant())).await; }

    /// What GNOME says about the extension when it does not answer.
    pub async fn why_absent(&self) -> Presence {
        let info = call(&self.bus, "org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell.Extensions", "GetExtensionInfo", Some(&(EXTENSION,).to_variant())).await;
        let info = info.map(|v| v.child_value(0)).filter(|i| i.n_children() > 0);
        let Some(info) = info else { return Presence::Missing };
        // GNOME's numbers: 3 is an extension that failed, 4 one made for other versions of GNOME.
        match glib::VariantDict::new(Some(&info)).lookup::<f64>("state").ok().flatten() {
            Some(3.0) => Presence::Missing,
            Some(4.0) => Presence::Unsupported,
            _ => Presence::Off,
        }
    }

    /// Presses the paste keys in the window the user came from.
    pub async fn paste(&self) -> PasteResult {
        let result = call(&self.bus, SHELL, SHELL_PATH, SHELL_IFACE, "Paste", None).await.and_then(|v| v.get::<(String,)>());
        match result.as_ref().map(|r| r.0.as_str()) {
            Some("ok") => PasteResult::Pasted,
            Some("keys-held") => PasteResult::KeysHeld,
            Some("not-taken") => PasteResult::NotTaken,
            Some(_) => PasteResult::NoWindow,
            None => PasteResult::NoExtension,
        }
    }

    /// Reads the formats in order. Those that fail are left out; `max` limits all of them together.
    pub async fn read(&self, serial: u64, formats: Vec<String>, max: u64) -> Read {
        let (mut content, mut left) = (Content::default(), max);
        for format in formats {
            match self.read_one(serial, &format, left).await {
                // A program that has just lost the clipboard may send nothing at all.
                Some(Piece::Done(d)) if d.is_empty() => {}
                Some(Piece::Done(d)) => { left -= d.len() as u64; content.formats.push((format, d)) }
                Some(Piece::TooLarge) => return Read::TooLarge,
                None => {}
            }
        }
        if content.formats.is_empty() { Read::Failed } else { Read::Done(content) }
    }

    async fn read_one(&self, serial: u64, format: &str, max: u64) -> Option<Piece> {
        let (r, w) = std::io::pipe().ok()?;
        let fds = gio::UnixFDList::new();
        let index = fds.append(&w).ok()?;
        drop(w);
        let args = glib::Variant::tuple_from_iter([serial.to_variant(), format.to_variant(), glib::variant::Handle(index).to_variant()]);
        let call = self.bus.call_with_unix_fd_list_future(Some(SHELL), SHELL_PATH, SHELL_IFACE, "Read", Some(&args), None,
            gio::DBusCallFlags::NONE, i32::MAX, Some(&fds));
        drop(fds);
        // The call holds the last writing end on this side, so the pipe ends when the call does.
        let call = glib::spawn_future_local(call);
        let piece = gio::spawn_blocking(move || drain(r, max)).await.ok()?;
        match piece {
            Some(Piece::Done(d)) => call.await.ok()?.ok().map(|_| Piece::Done(d)),
            other => { call.abort(); other }
        }
    }
}

enum Piece { Done(Vec<u8>), TooLarge }

/// `None` when the program stopped sending.
fn drain(mut r: PipeReader, max: u64) -> Option<Piece> {
    use rustix::event::{PollFd, PollFlags, poll};
    let (mut out, mut buf) = (vec![], vec![0; 64 * 1024]);
    loop {
        match poll(&mut [PollFd::new(&r, PollFlags::IN)], Some(&STALL)) {
            Ok(0) => return None,
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return None,
        }
        match r.read(&mut buf).ok()? {
            0 => return Some(Piece::Done(out)),
            n => out.extend_from_slice(&buf[..n]),
        }
        if out.len() as u64 > max { return Some(Piece::TooLarge) }
    }
}

fn announcement(v: &glib::Variant) -> Option<Announcement> {
    let (serial, formats, app, by_shell) = v.get::<(u64, Vec<String>, String, bool)>()?;
    Some(Announcement { serial, formats, source_app: Some(app).filter(|a| !a.is_empty()), by_shell })
}

async fn call(bus: &gio::DBusConnection, dest: &str, path: &str, iface: &str, method: &str, args: Option<&glib::Variant>) -> Option<glib::Variant> {
    bus.call_future(Some(dest), path, iface, method, args, None, gio::DBusCallFlags::NO_AUTO_START, 5000).await.ok()
}

async fn greet(link: Rc<ShellLink>, emit: Rc<impl Fn(Event)>) {
    let version = call(&link.bus, SHELL, SHELL_PATH, "org.freedesktop.DBus.Properties", "Get", Some(&(SHELL_IFACE, "Version").to_variant())).await
        .and_then(|v| v.get::<(glib::Variant,)>()?.0.get::<u32>());
    let Some(version) = version else { return };
    if version != SHELL_VERSION { return emit(Event::Presence(Presence::WrongVersion(version))) }
    if let Some(a) = call(&link.bus, SHELL, SHELL_PATH, SHELL_IFACE, "Current", None).await.as_ref().and_then(announcement)
        && a.serial > link.heard.get() {
        link.heard.set(a.serial);
        emit(Event::AlreadyThere(a));
    }
    emit(Event::Presence(Presence::Here));
}

async fn explain_absence(link: Rc<ShellLink>, emit: Rc<impl Fn(Event)>) { emit(Event::Presence(link.why_absent().await)) }
