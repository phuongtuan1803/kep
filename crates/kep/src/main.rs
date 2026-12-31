// SPDX-License-Identifier: GPL-3.0-or-later
mod ids;
mod link;
mod service;
mod testing;

use gtk::{gio, glib, prelude::*};
use std::cell::OnceCell;
use std::rc::Rc;

fn main() -> glib::ExitCode {
    let app = gtk::Application::new(Some(ids::APP), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    let running: Rc<OnceCell<(Rc<service::Service>, gio::ApplicationHoldGuard)>> = Rc::default();
    app.connect_startup(move |app| {
        let Some(bus) = app.dbus_connection() else { eprintln!("Kep needs a session bus"); return app.quit() };
        let service = service::Service::start(&bus);
        if std::env::var_os("KEP_TEST").is_some() { testing::export(&bus, service.clone()) }
        let _ = running.set((service, app.hold()));
    });
    app.connect_command_line(|_, _| glib::ExitCode::SUCCESS);
    app.run()
}
