// SPDX-License-Identifier: GPL-3.0-or-later
mod clip;
mod config;
mod i18n;
mod ids;
mod link;
mod service;
mod setup;
mod testing;
mod ui;

use gtk::{gio, glib, prelude::*};
use std::cell::OnceCell;
use std::rc::Rc;
use config::Config;
use service::Service;
use ui::popup::Popup;

fn main() -> glib::ExitCode {
    let app = gtk::Application::new(Some(ids::APP), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    let running: Rc<OnceCell<App>> = Rc::default();
    let r = running.clone();
    app.connect_startup(move |app| {
        let Some(bus) = app.dbus_connection() else { eprintln!("Kep needs a session bus"); return app.quit() };
        let config = Config::load();
        let service = Service::start(&bus, config.limits());
        let (s, c) = (service.clone(), config.clone());
        config.on_change(move |key| if key.starts_with("max-") { s.set_limits(c.limits()) });
        let popup = Popup::new(app, service.clone(), &config);
        let p = popup.clone();
        service.on_show(move |_| p.toggle(true));
        let (a, c, s) = (app.clone(), config.clone(), service.clone());
        popup.on_settings(move || show_settings(&a, &c, &s));
        if std::env::var_os("KEP_TEST").is_some() { testing::export(&bus, service.clone(), popup.clone()) }
        // At login GNOME may still be loading its extensions.
        let (s, c) = (service.clone(), config.clone());
        let wait = std::time::Duration::from_secs(if std::env::var_os("KEP_TEST").is_some() { 3 } else { 30 });
        glib::timeout_add_local_once(wait, move || if c.turned_on() { glib::spawn_future_local(async move { s.warn_if_not_recording().await }); });
        let _ = r.set(App { popup, config, service, _hold: app.hold() });
    });
    // Started at login with --service: no window. Started from the app grid: the history, or the first steps.
    app.connect_command_line(move |app, line| {
        let args = line.arguments();
        let has = |name: &str| args.iter().any(|a| a == name);
        let Some(me) = running.get() else { return glib::ExitCode::FAILURE };
        if has("--service") { return glib::ExitCode::SUCCESS }
        if has("--settings") { show_settings(app, &me.config, &me.service) }
        else if me.config.turned_on() { me.popup.toggle(false) }
        else if !raise(app) { ui::first_run::open(app, &me.config, &me.service) }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

struct App { popup: Rc<Popup>, config: Rc<Config>, service: Rc<Service>, _hold: gio::ApplicationHoldGuard }

/// Settings and first steps are open once at most.
fn raise(app: &gtk::Application) -> bool {
    let open = app.windows().into_iter().find(|w| w.has_css_class("panel"));
    if let Some(w) = &open { w.present() }
    open.is_some()
}

fn show_settings(app: &gtk::Application, config: &Rc<Config>, service: &Rc<Service>) {
    if !raise(app) { ui::settings::open(app, config, service) }
}
