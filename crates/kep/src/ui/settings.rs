//! The settings window.

use super::panel::{self, button, choice, row, text};
use super::popup::problem;
use crate::config::Config;
use crate::i18n::{tr, tr1};
use crate::service::Service;
use crate::setup::{self, Refused};
use gtk::{gdk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub fn open(app: &gtk::Application, config: &Rc<Config>, service: &Rc<Service>) {
    let Some(settings) = config.settings().cloned() else { return super::first_run::open(app, config, service) };
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let window = panel::window(app, config, tr("Kep settings"), &body);

    let state = text("", "state");
    body.append(&state);

    let s = settings.clone();
    body.append(&row(tr("Colour"), "", &choice("color", &[("system", tr("Like the system")), ("light", tr("Light")), ("dark", tr("Dark"))], &settings.string("color"), move |v| { let _ = s.set_string("color", v); })));
    let s = settings.clone();
    body.append(&row(tr("Images"), "", &choice("image-column", &[("grid", tr("Even grid")), ("large", tr("One large"))], &settings.string("image-column"), move |v| { let _ = s.set_string("image-column", v); })));
    shortcut(&body, &window, config, service);

    for (key, label, hint, step) in [("max-items", tr("Most items to keep"), tr("The oldest go first. Pinned items stay."), 100.0), ("max-megabytes", tr("Most space to use, in MB"), "", 100.0)] {
        let spin = gtk::SpinButton::with_range(50.0, if key == "max-items" { 50_000.0 } else { 100_000.0 }, step);
        spin.set_widget_name(key);
        spin.set_value(settings.uint(key) as f64);
        // Typing "20000" passes through "2". Items must not be removed for that.
        let (s, wait) = (settings.clone(), Rc::new(Cell::new(0u32)));
        spin.connect_value_changed(move |spin| {
            let turn = wait.get() + 1;
            wait.set(turn);
            let (s, wait, value) = (s.clone(), wait.clone(), spin.value() as u32);
            glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || if wait.get() == turn { let _ = s.set_uint(key, value); });
        });
        body.append(&row(label, hint, &spin));
    }

    let pause = gtk::Switch::builder().name("pause").active(service.is_paused()).build();
    let srv = service.clone();
    pause.connect_active_notify(move |p| if p.is_active() != srv.is_paused() { srv.set_paused(p.is_active()) });
    body.append(&row(tr("Pause"), tr("New copies are not saved until you resume or log in again."), &pause));
    clear(&body, service);

    let power = button("power", "", "plain");
    let power_row = row(tr("Kep"), tr("Do this before you uninstall Kep: it gives the shortcuts back."), &power);
    body.append(&power_row);
    let (c, srv, a, w) = (config.clone(), service.clone(), app.clone(), window.downgrade());
    power.connect_clicked(move |_| if c.turned_on() { setup::turn_off(&c) } else {
        if let Some(w) = w.upgrade() { w.destroy() }
        super::first_run::open(&a, &c, &srv);
    });
    body.append(&panel::privacy());

    let (srv, c, st, pw, ps) = (service.clone(), config.clone(), state.downgrade(), power.downgrade(), pause.downgrade());
    let refresh = Rc::new(move || {
        let (Some(state), Some(power), Some(pause)) = (st.upgrade(), pw.upgrade(), ps.upgrade()) else { return };
        let said = if c.turned_on() { problem(&srv.health()) } else { Some(tr("Kep is off. New copies are not saved.").into()) };
        state.set_visible(said.is_some());
        state.set_text(&said.unwrap_or_default());
        power.set_label(if c.turned_on() { tr("Turn off") } else { tr("Turn on…") });
        pause.set_active(srv.is_paused());
    });
    refresh();
    let r = refresh.clone();
    service.on_change(move || r());
    config.on_change(move |key| if key == "turned-on" { refresh() });
    let (a, c) = (app.clone(), config.clone());
    window.connect_close_request(move |_| { if !c.turned_on() { a.quit() } glib::Propagation::Proceed });
    window.present();
}

fn shortcut(body: &gtk::Box, window: &gtk::Window, config: &Rc<Config>, service: &Rc<Service>) {
    let b = button("shortcut", &setup::label(&config.shortcut()), "plain");
    let (say, anyway) = (text("", "hint"), button("anyway", tr("Use it anyway"), "plain"));
    say.set_hexpand(true);
    let answer = gtk::Box::builder().visible(false).css_classes(["answer"]).build();
    answer.append(&say); answer.append(&anyway);
    body.append(&row(tr("Shortcut"), tr("Click, then press the new keys."), &b));
    body.append(&answer);
    let (listening, wanted) = (Rc::new(Cell::new(false)), Rc::new(RefCell::new(String::new())));
    let l = listening.clone();
    let an = answer.clone();
    let srv = service.clone();
    b.connect_clicked(move |b| {
        an.set_visible(false);
        let (srv, l, b) = (srv.clone(), l.clone(), b.clone());
        glib::spawn_future_local(async move { srv.capture_shortcuts(true).await; l.set(true); b.set_label(tr("Press the keys…")) });
    });

    let c = config.clone();
    let (b2, an, w2) = (b.clone(), answer.clone(), wanted.clone());
    let any = anyway.clone();
    let try_it = Rc::new(move |accel: &str, force: bool| {
        let refused = setup::change_shortcut(&c, accel, force).err();
        b2.set_label(&setup::label(&c.shortcut()));
        an.set_visible(refused.is_some());
        any.set_visible(matches!(refused, Some(Refused::Used(_))));
        w2.replace(accel.into());
        if let Some(Refused::Never(t) | Refused::Used(t)) = refused { say.set_text(&format!("{}: {t}", setup::label(accel))) }
    });
    let t = try_it.clone();
    anyway.connect_clicked(move |_| { let a = wanted.borrow().clone(); t(&a, true) });

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (c, b, srv) = (config.clone(), b, service.clone());
    keys.connect_key_pressed(move |k, key, _, mods| {
        if !listening.get() { return glib::Propagation::Proceed }
        // A modifier alone is only the beginning.
        if k.current_event().and_then(|e| e.downcast::<gdk::KeyEvent>().ok()).is_some_and(|e| e.is_modifier()) { return glib::Propagation::Stop }
        listening.set(false);
        let srv = srv.clone();
        glib::spawn_future_local(async move { srv.capture_shortcuts(false).await });
        if key == gdk::Key::Escape { b.set_label(&setup::label(&c.shortcut())) }
        else { try_it(&gtk::accelerator_name(key.to_lower(), mods & gtk::accelerator_get_default_mod_mask()), false) }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
}

/// Asks first, in place.
fn clear(body: &gtk::Box, service: &Rc<Service>) {
    let ask = button("clear", tr("Clear…"), "plain");
    let r = row(tr("Clear the history"), "", &ask);
    body.append(&r);
    let sure = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).css_classes(["answer"]).build();
    let what = text("", "say");
    let pinned = gtk::CheckButton::builder().name("clear-pinned").label(tr("Also delete pinned items")).build();
    let (no, yes) = (button("clear-no", tr("Cancel"), "plain"), button("clear-yes", tr("Delete"), "danger"));
    let acts = gtk::Box::builder().halign(gtk::Align::End).css_classes(["acts"]).build();
    acts.append(&no); acts.append(&yes);
    sure.append(&what); sure.append(&pinned); sure.append(&acts);
    body.append(&sure);

    let count = { let (s, p, w, y) = (service.clone(), pinned.clone(), what.clone(), yes.clone()); Rc::new(move || {
        let n = s.snapshot().iter().filter(|i| p.is_active() || !i.pinned).count();
        w.set_text(&if n == 0 { tr("There is nothing to delete.").to_string() } else if n == 1 { tr("Delete 1 item? This cannot be undone.").to_string() } else { tr1("Delete {} items? This cannot be undone.", n) });
        y.set_sensitive(n > 0);
    }) };
    let c = count.clone();
    pinned.connect_toggled(move |_| c());
    let (s, p, a) = (sure.clone(), pinned.clone(), ask.clone());
    ask.connect_clicked(move |_| { p.set_active(false); count(); s.set_visible(true); a.set_sensitive(false) });
    let hide = Rc::new(move || { sure.set_visible(false); ask.set_sensitive(true) });
    let h = hide.clone();
    no.connect_clicked(move |_| h());
    let s = service.clone();
    yes.connect_clicked(move |_| { s.clear(!pinned.is_active()); hide() });
}
