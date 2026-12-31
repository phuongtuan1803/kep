// SPDX-License-Identifier: GPL-3.0-or-later
mod clip;
mod i18n;
mod ids;
mod link;
mod service;
mod testing;
mod ui;

use gtk::{gio, glib, prelude::*};
use std::cell::OnceCell;
use std::rc::Rc;
use ui::popup::Popup;

fn main() -> glib::ExitCode {
    let app = gtk::Application::new(Some(ids::APP), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    let running: Rc<OnceCell<(Rc<Popup>, gio::ApplicationHoldGuard)>> = Rc::default();
    let r = running.clone();
    app.connect_startup(move |app| {
        let Some(bus) = app.dbus_connection() else { eprintln!("Kep needs a session bus"); return app.quit() };
        let service = service::Service::start(&bus);
        let popup = Popup::new(app, service.clone());
        let p = popup.clone();
        service.on_show(move |_| p.toggle(true));
        if std::env::var_os("KEP_TEST").is_some() { testing::export(&bus, service, popup.clone()) }
        let _ = r.set((popup, app.hold()));
    });
    // Started at login with --service: no window. Started from the app grid: the history.
    app.connect_command_line(move |_, line| {
        let quiet = line.arguments().iter().any(|a| a == "--service");
        if !quiet && let Some((popup, _)) = running.get() { popup.toggle(false) }
        glib::ExitCode::SUCCESS
    });
    app.run()
}
