//! The plain window that settings and the first start share.

use super::look;
use crate::config::Config;
use crate::i18n::tr;
use gtk::prelude::*;
use std::rc::Rc;

pub fn window(app: &gtk::Application, config: &Rc<Config>, title: &str, body: &gtk::Box) -> gtk::Window {
    let head = gtk::HeaderBar::builder().css_classes(["flat"]).build();
    body.add_css_class("body");
    let w = gtk::Window::builder().application(app).title(title).titlebar(&head).resizable(false).default_width(520).child(body).css_classes(["kep", "panel"]).build();
    let desktop = look::desktop();
    look::apply(&w, config.color(), desktop.as_ref());
    let (weak, c, d) = (w.downgrade(), config.clone(), desktop.clone());
    let follow = move || if let Some(w) = weak.upgrade() { look::apply(&w, c.color(), d.as_ref()) };
    let f = follow.clone();
    config.on_change(move |key| if key == "color" { f() });
    if let Some(d) = desktop {
        let id = d.connect_changed(Some("color-scheme"), move |_, _| follow());
        // Keeps the desktop's settings alive for as long as the window.
        let held = std::cell::RefCell::new(Some((d, id)));
        w.connect_destroy(move |_| if let Some((d, id)) = held.take() { d.disconnect(id) });
    }
    let keys = gtk::EventControllerKey::new();
    let weak = w.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape && let Some(w) = weak.upgrade() { w.close(); return gtk::glib::Propagation::Stop }
        gtk::glib::Propagation::Proceed
    });
    w.add_controller(keys);
    w
}

pub fn text(t: &str, class: &str) -> gtk::Label {
    gtk::Label::builder().label(t).xalign(0.0).wrap(true).max_width_chars(52).css_classes([class]).build()
}

pub fn button(name: &str, label: &str, class: &str) -> gtk::Button {
    gtk::Button::builder().name(name).label(label).css_classes(["act", class]).build()
}

/// A label on the left and its control on the right.
pub fn row(label: &str, hint: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let name = text(label, "name");
    name.set_mnemonic_widget(Some(control));
    words.append(&name);
    if !hint.is_empty() { words.append(&text(hint, "hint")) }
    control.set_valign(gtk::Align::Center);
    let r = gtk::Box::builder().css_classes(["row"]).build();
    r.append(&words); r.append(control);
    r
}

/// Buttons of which one is on.
pub fn choice(name: &str, options: &[(&str, &str)], now: &str, chosen: impl Fn(&str) + 'static) -> gtk::Box {
    let b = gtk::Box::builder().css_classes(["linked", "choice"]).build();
    let chosen = Rc::new(chosen);
    let mut first: Option<gtk::ToggleButton> = None;
    for (value, label) in options {
        let t = gtk::ToggleButton::builder().label(*label).name(format!("{name}-{value}")).active(*value == now).build();
        if let Some(f) = &first { t.set_group(Some(f)) } else { first = Some(t.clone()) }
        let (value, chosen) = (value.to_string(), chosen.clone());
        t.connect_toggled(move |t| if t.is_active() { chosen(&value) });
        t.connect_clicked(|t| if !t.is_active() { t.set_active(true) });
        b.append(&t);
    }
    b
}

pub fn privacy() -> gtk::Label {
    text(tr("The history stays on this computer and is not encrypted. Kep never connects to the internet. Passwords are left out when your password manager marks them."), "hint")
}
