//! Says what turning Kep on changes, and changes nothing before the user agrees.

use super::panel;
use super::popup::problem;
use crate::config::Config;
use crate::i18n::{tr, tr1};
use crate::service::{Health, Service};
use crate::setup;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

pub fn open(app: &gtk::Application, config: &Rc<Config>, service: &Rc<Service>) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let window = panel::window(app, config, "Kep", &body);
    let key = setup::label(&config.shortcut());
    body.append(&panel::text(tr("Everything you copied, one shortcut away"), "headline"));
    if config.settings().is_none() {
        body.append(&panel::text(&problem(&Health::ExtensionMissing).unwrap_or_default(), "say"));
        return window.present();
    }
    body.append(&panel::text(&tr1("Press {} to see your copied texts, images and files, and paste any of them.", &key), "say"));
    body.append(&panel::text(tr("Turning Kep on makes these changes:"), "name"));
    let mut changes = vec![tr("Kep starts when you log in.").to_string(), tr1("{} opens the history.", &key)];
    changes.extend(setup::other_uses(&config.shortcut()).iter().map(setup::describe));
    if setup::extensions_are_off() { changes.push(tr("GNOME extensions are switched off now. They are switched on again, including others you have installed.").into()) }
    for c in changes {
        let r = gtk::Box::builder().css_classes(["change"]).build();
        r.append(&gtk::Image::builder().icon_name("object-select-symbolic").valign(gtk::Align::Start).build());
        r.append(&panel::text(&c, "say"));
        body.append(&r);
    }
    body.append(&panel::text(tr("Turning Kep off in the settings gives the shortcuts back."), "say"));
    body.append(&panel::privacy());
    let (later, on) = (panel::button("later", tr("Not now"), "plain"), panel::button("turn-on", tr("Turn on"), "main"));
    let acts = gtk::Box::builder().halign(gtk::Align::End).css_classes(["acts"]).build();
    acts.append(&later); acts.append(&on);
    body.append(&acts);
    let w = window.clone();
    later.connect_clicked(move |_| w.close());

    let result = Rc::new(Cell::new(false));
    let (config, service, key) = (config.clone(), service.clone(), key.clone());
    let (w, r) = (window.downgrade(), result.clone());
    on.connect_clicked(move |_| {
        setup::turn_on(&config);
        r.set(true);
        let (service, w, key) = (service.clone(), w.clone(), key.clone());
        // The extension answers within a moment, or only after the next login.
        gtk::glib::spawn_future_local(async move {
            for _ in 0..30 {
                if service.health() == Health::Ok { break }
                gtk::glib::timeout_future(std::time::Duration::from_millis(100)).await;
            }
            let Some(window) = w.upgrade() else { return };
            let done = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["body"]).build();
            let (title, say) = match service.health() {
                Health::Ok => (tr("Kep is on"), tr1("Copy something, then press {}.", &key)),
                Health::ExtensionMissing | Health::ExtensionOff => (tr("One last step"), tr1("Log out and in once, so that GNOME loads the extension. After that, press {}.", &key)),
                other => (tr("Kep cannot start"), problem(&other).unwrap_or_default()),
            };
            done.append(&panel::text(title, "headline"));
            done.append(&panel::text(&say, "say"));
            let close = panel::button("close", tr("Close"), "main");
            close.set_halign(gtk::Align::End);
            let w = window.clone();
            close.connect_clicked(move |_| w.close());
            done.append(&close);
            window.set_child(Some(&done));
            close.grab_focus();
        });
    });
    // Nothing was turned on, so there is no reason to keep running.
    let app = app.clone();
    window.connect_close_request(move |_| { if !result.get() { app.quit() } gtk::glib::Propagation::Proceed });
    on.grab_focus();
    window.present();
}
