//! A window into the running app for the end-to-end tests. Exists only with KEP_TEST=1.

use crate::ids::*;
use crate::service::Service;
use crate::ui::image_column::ImageLayout;
use crate::ui::popup::{ColorMode, Popup};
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
