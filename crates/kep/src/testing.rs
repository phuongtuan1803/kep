//! A window into the running app for the end-to-end tests. Exists only with KEP_TEST=1.

use crate::ids::*;
use crate::service::Service;
use crate::ui::image_column::ImageLayout;
use crate::ui::look::ColorMode;
use crate::ui::popup::Popup;
use gtk::{gio, prelude::*};
use std::rc::Rc;

const IFACE: &str = "io.github.kep.AppTest1";
const XML: &str = r#"<node><interface name="io.github.kep.AppTest1">
<method name="Health"><arg type="s" direction="out"/></method>
<method name="Items"><arg type="a(xsstbu)" direction="out"/></method>
<method name="SkippedTooLarge"><arg type="b" direction="out"/></method>
<method name="Delete"><arg type="x" direction="in"/></method>
<method name="Undo"><arg type="x" direction="in"/></method>
<method name="Pin"><arg type="x" direction="in"/><arg type="b" direction="in"/></method>
<method name="State"><arg type="a(ss)" direction="out"/></method>
<method name="Pick"/>
<method name="LastNotice"><arg type="s" direction="out"/></method>
<method name="Look"><arg type="b" direction="in"/><arg type="b" direction="in"/></method>
<method name="Press"><arg type="s" direction="in"/><arg type="b" direction="out"/></method>
<method name="Texts"><arg type="as" direction="out"/></method>
<method name="Pause"><arg type="b" direction="in"/></method>
</interface></node>"#;

pub fn export(bus: &gio::DBusConnection, service: Rc<Service>, popup: Rc<Popup>) {
    let node = gio::DBusNodeInfo::for_xml(XML).expect("valid interface");
    let iface = node.lookup_interface(IFACE).expect("declared above");
    let done = bus.register_object(APP_PATH, &iface).method_call(move |_, _, _, _, method, args, inv| {
        let reply = match method {
            "Health" => Some((format!("{:?}", service.health()),).to_variant()),
            "Items" => {
                let items: Vec<_> = service.snapshot().iter()
                    .map(|i| (i.id, format!("{:?}", i.kind), i.preview.clone(), i.size, i.pinned, i.width)).collect();
                Some((items,).to_variant())
            }
            "SkippedTooLarge" => Some((service.take_skipped_too_large(),).to_variant()),
            "State" => Some((popup.state(),).to_variant()),
            "LastNotice" => Some((service.last_notice(),).to_variant()),
            "Press" => { let name: String = args.child_get(0); Some((other_windows().any(|w| press(&w, &name)),).to_variant()) }
            "Texts" => { let mut t = vec![]; other_windows().for_each(|w| texts(&w, &mut t)); Some((t,).to_variant()) }
            "Pick" => { popup.pick_selected(); None }
            "Look" => {
                popup.set_look(if args.child_get(0) { ColorMode::Dark } else { ColorMode::Light }, if args.child_get(1) { ImageLayout::Large } else { ImageLayout::Grid });
                None
            }
            "Delete" => { service.delete(args.child_get(0)); None }
            "Undo" => { service.undo_delete(args.child_get(0)); None }
            "Pin" => { service.set_pinned(args.child_get(0), args.child_get(1)); None }
            _ => { service.set_paused(args.child_get(0)); None }
        };
        inv.return_value(reply.as_ref());
    }).build();
    if let Err(e) = done { eprintln!("Kep: no test interface: {e}") }
}

/// Every open window except the history.
fn other_windows() -> impl Iterator<Item = gtk::Widget> {
    gtk::Window::list_toplevels().into_iter().filter(|w| w.is_visible() && w.has_css_class("panel"))
}

fn children(w: &gtk::Widget) -> impl Iterator<Item = gtk::Widget> { std::iter::successors(w.first_child(), |c| c.next_sibling()) }

fn press(w: &gtk::Widget, name: &str) -> bool {
    if w.widget_name() == name && w.is_mapped() && w.is_sensitive() {
        if let Some(s) = w.downcast_ref::<gtk::Switch>() { s.set_active(!s.is_active()) }
        else if let Some(c) = w.downcast_ref::<gtk::CheckButton>() { c.set_active(!c.is_active()) }
        else if let Some(s) = w.downcast_ref::<gtk::SpinButton>() { s.set_value(s.value() - s.adjustment().step_increment()) }
        else if let Some(b) = w.downcast_ref::<gtk::Button>() { b.emit_clicked() }
        return true;
    }
    children(w).any(|c| press(&c, name))
}

fn texts(w: &gtk::Widget, out: &mut Vec<String>) {
    if !w.is_mapped() { return }
    if let Some(l) = w.downcast_ref::<gtk::Label>() { out.push(l.text().into()) }
    children(w).for_each(|c| texts(&c, out));
}
