//! The left column: text, links, code and colours.

use crate::i18n::age;
use gtk::{gdk, gio, glib, pango, prelude::*};
use kep_core::content::Kind;
use kep_core::store::Item;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

type Obj = glib::BoxedAnyObject;

/// More than fits on the screen.
const SHORT: usize = 30;

struct Row { root: gtk::Box, swatch: gtk::Picture, label: gtk::Label, pin: gtk::Image, age: gtk::Label, id: Cell<i64>, used_at: Cell<i64> }

pub struct TextColumn {
    pub root: gtk::ScrolledWindow,
    list: gtk::ListView,
    store: gio::ListStore,
    selection: gtk::SingleSelection,
    all: RefCell<Vec<Obj>>,
    short: Cell<bool>,
    rows: Rc<RefCell<HashMap<gtk::ListItem, Rc<Row>>>>,
}

impl TextColumn {
    pub fn new(pick: Rc<dyn Fn(i64)>) -> Self {
        let store = gio::ListStore::new::<Obj>();
        let selection = gtk::SingleSelection::new(Some(store.clone()));
        let rows: Rc<RefCell<HashMap<gtk::ListItem, Rc<Row>>>> = Rc::default();
        let factory = gtk::SignalListItemFactory::new();
        let (made, bound) = (rows.clone(), rows.clone());
        factory.connect_setup(move |_, li| {
            let row = Rc::new(Row::new());
            let click = gtk::GestureClick::new();
            let (r, pick) = (Rc::downgrade(&row), pick.clone());
            click.connect_released(move |_, _, _, _| if let Some(r) = r.upgrade() { pick(r.id.get()) });
            row.root.add_controller(click);
            let li = li.downcast_ref::<gtk::ListItem>().expect("a list item");
            li.set_child(Some(&row.root));
            made.borrow_mut().insert(li.clone(), row);
        });
        factory.connect_bind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("a list item");
            let Some(item) = li.item().and_downcast::<Obj>() else { return };
            if let Some(row) = bound.borrow().get(li) { row.show(&item.borrow::<Rc<Item>>()) }
        });
        let gone = rows.clone();
        factory.connect_teardown(move |_, li| {
            if let Some(li) = li.downcast_ref::<gtk::ListItem>() { gone.borrow_mut().remove(li); }
        });
        let list = gtk::ListView::builder().model(&selection).factory(&factory).can_focus(false).build();
        let root = gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).can_focus(false).build();
        root.add_css_class("texts");
        TextColumn { root, list, store, selection, all: RefCell::default(), short: Cell::new(true), rows }
    }

    pub fn set_items(&self, items: &[Rc<Item>]) {
        let new: Vec<Obj> = items.iter().map(|i| Obj::new(i.clone())).collect();
        let shown = if self.short.get() { new.len().min(SHORT) } else { new.len() };
        self.store.splice(0, self.store.n_items(), &new[..shown]);
        self.all.replace(new);
    }

    /// GTK keeps some two hundred rows alive, and styling them all again makes opening slower. So the list is short
    /// while the popup is closed, and gets the rest right after it is on screen.
    pub fn set_short(&self, short: bool) {
        if self.short.replace(short) == short { return }
        let (all, now) = (self.all.borrow(), self.store.n_items() as usize);
        if short && now > SHORT { self.store.splice(SHORT as u32, (now - SHORT) as u32, &[] as &[Obj]) }
        if !short && now < all.len() { self.store.splice(now as u32, 0, &all[now..]) }
    }

    pub fn set_lines(&self, lines: i32) {
        for r in self.rows.borrow().values() { r.label.set_lines(lines); r.label.set_wrap(lines > 1) }
        LINES.set(lines);
    }

    pub fn select(&self, position: usize) {
        if position as u32 >= self.store.n_items() { return }
        self.selection.set_selected(position as u32);
        self.list.scroll_to(position as u32, gtk::ListScrollFlags::NONE, None);
    }

    pub fn row_count(&self) -> usize { self.rows.borrow().len() }

    pub fn refresh_ages(&self) { for r in self.rows.borrow().values().filter(|r| r.root.parent().is_some()) { set_text(&r.age, &age(r.used_at.get())) } }

    pub fn shows_whole(&self, id: i64) -> bool {
        let rows = self.rows.borrow();
        let Some(r) = rows.values().find(|r| r.id.get() == id && r.root.is_mapped()) else { return false };
        r.root.compute_bounds(&self.root).is_some_and(|b| b.y() >= 0.0 && b.y() + b.height() <= self.root.height() as f32)
    }
}

thread_local!(static LINES: Cell<i32> = const { Cell::new(2) });

impl Row {
    fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let swatch = gtk::Picture::builder().width_request(14).height_request(14).content_fit(gtk::ContentFit::Fill)
            .valign(gtk::Align::Center).overflow(gtk::Overflow::Hidden).css_classes(["swatch"]).build();
        let label = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).lines(LINES.get())
            .wrap(LINES.get() > 1).wrap_mode(pango::WrapMode::WordChar).valign(gtk::Align::BaselineFill).build();
        let pin = gtk::Image::builder().icon_name("view-pin-symbolic").valign(gtk::Align::Start).css_classes(["pin"]).build();
        let age = gtk::Label::builder().valign(gtk::Align::Baseline).css_classes(["age"]).build();
        root.append(&swatch); root.append(&label); root.append(&pin); root.append(&age);
        Row { root, swatch, label, pin, age, id: Cell::new(0), used_at: Cell::new(0) }
    }

    fn show(&self, i: &Item) {
        self.id.set(i.id);
        self.used_at.set(i.used_at);
        let one_line = i.preview.split_whitespace().collect::<Vec<_>>().join(" ");
        self.label.set_text(&one_line);
        if matches!(i.kind, Kind::Code | Kind::Color) { self.label.add_css_class("code") } else { self.label.remove_css_class("code") }
        let color = (i.kind == Kind::Color).then(|| gdk::RGBA::parse(&one_line).ok()).flatten();
        self.swatch.set_visible(color.is_some());
        self.swatch.set_paintable(color.map(one_pixel).as_ref());
        self.pin.set_visible(i.pinned);
        self.age.set_text(&age(i.used_at));
    }
}

/// Setting the same text again would still make GTK lay out the row again.
pub fn set_text(label: &gtk::Label, text: &str) { if label.text() != text { label.set_text(text) } }

fn one_pixel(c: gdk::RGBA) -> gdk::MemoryTexture {
    let px = [c.red(), c.green(), c.blue(), c.alpha()].map(|v| (v * 255.0).round() as u8);
    gdk::MemoryTexture::new(1, 1, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from(&px), 4)
}
