//! The right column: images and copied files, as an even grid or under one large picture.

use crate::i18n::{age, tr};
use super::text_column::set_text;
use crate::service::Service;
use gtk::{gdk, gio, glib, pango, prelude::*};
use kep_core::content::Kind;
use kep_core::store::Item;
use kep_core::thumb::decode_scaled;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageLayout { Grid, Large }

type Obj = glib::BoxedAnyObject;
/// Up to three items side by side, and which of them is selected.
#[derive(Clone, PartialEq)]
struct Cells { items: Vec<Rc<Item>>, selected: Option<i64>, layout: ImageLayout }

const KEEP: usize = 48;
const SHORT: usize = 8;
/// Height of the small pictures under the large one, and of their row.
const SMALL: i32 = 181;
const STRIP: i32 = SMALL + 4;

struct Tile { root: gtk::Box, picture: gtk::Picture, caption: gtk::Box, name: gtk::Label, side: gtk::Label, item: RefCell<Option<Rc<Item>>> }
struct Row { root: gtk::Box, tiles: [Rc<Tile>; 3] }

pub struct ImageColumn {
    pub root: gtk::Box,
    service: Rc<Service>,
    big: gtk::Overlay, big_picture: gtk::Picture, big_file: gtk::Label, big_name: gtk::Label, big_side: gtk::Label,
    scroller: gtk::ScrolledWindow,
    list: gtk::ListView,
    store: gio::ListStore,
    rows: RefCell<HashMap<gtk::ListItem, Rc<Row>>>,
    items: RefCell<Vec<Rc<Item>>>,
    selected: Cell<usize>,
    active: Cell<bool>,
    short: Cell<bool>,
    layout: Cell<ImageLayout>,
    textures: RefCell<HashMap<i64, gdk::Texture>>,
    /// Size of each copied file, or `None` when it is gone. Looked up again on every opening.
    files: RefCell<HashMap<i64, Option<u64>>>,
}

impl ImageColumn {
    pub fn new(service: Rc<Service>, pick: Rc<dyn Fn(i64)>) -> Rc<Self> {
        let store = gio::ListStore::new::<Obj>();
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::builder().model(&gtk::NoSelection::new(Some(store.clone()))).factory(&factory).can_focus(false).build();
        let scroller = gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).can_focus(false).build();
        let big_picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true)
            .overflow(gtk::Overflow::Hidden).css_classes(["picture"]).build();
        let big_file = gtk::Label::builder().wrap(true).wrap_mode(pango::WrapMode::WordChar).lines(6).ellipsize(pango::EllipsizeMode::End).css_classes(["bigname"]).build();
        let (big_name, big_side) = (gtk::Label::new(None), gtk::Label::builder().css_classes(["age"]).build());
        big_name.set_ellipsize(pango::EllipsizeMode::End);
        let badge = gtk::Box::builder().halign(gtk::Align::Start).valign(gtk::Align::End).css_classes(["badge"]).build();
        badge.append(&big_name); badge.append(&big_side);
        let big = gtk::Overlay::builder().child(&big_picture).overflow(gtk::Overflow::Hidden).css_classes(["big"]).build();
        big.add_overlay(&big_file); big.add_overlay(&badge);
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).css_classes(["images"]).build();
        root.append(&big); root.append(&scroller);
        let me = Rc::new(ImageColumn {
            root, service, big, big_picture, big_file, big_name, big_side, scroller, list, store, rows: RefCell::default(), items: RefCell::default(),
            selected: Cell::new(0), active: Cell::new(false), short: Cell::new(true), layout: Cell::new(ImageLayout::Grid),
            textures: RefCell::default(), files: RefCell::default(),
        });
        let click = gtk::GestureClick::new();
        let (weak, p) = (Rc::downgrade(&me), pick.clone());
        click.connect_released(move |_, _, _, _| if let Some(id) = weak.upgrade().and_then(|me| me.selected_id()) { p(id) });
        me.big.add_controller(click);
        let weak = Rc::downgrade(&me);
        factory.connect_setup(move |_, li| {
            let Some(me) = weak.upgrade() else { return };
            let row = Rc::new(Row::new(&pick));
            let li = li.downcast_ref::<gtk::ListItem>().expect("a list item");
            li.set_child(Some(&row.root));
            me.rows.borrow_mut().insert(li.clone(), row);
        });
        let weak = Rc::downgrade(&me);
        factory.connect_bind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("a list item");
            let (Some(me), Some(o)) = (weak.upgrade(), li.item().and_downcast::<Obj>()) else { return };
            let row = me.rows.borrow().get(li).cloned();
            if let Some(row) = row { me.show_row(&row, &o.borrow::<Cells>()) }
        });
        let weak = Rc::downgrade(&me);
        factory.connect_teardown(move |_, li| {
            if let (Some(me), Some(li)) = (weak.upgrade(), li.downcast_ref::<gtk::ListItem>()) { me.rows.borrow_mut().remove(li); }
        });
        me
    }

    pub fn set_items(self: &Rc<Self>, items: Vec<Rc<Item>>) {
        for i in items.iter().take(8) { self.load(i) }
        self.items.replace(items);
        self.arrange();
    }

    /// See the text column.
    pub fn set_short(self: &Rc<Self>, short: bool) { if self.short.replace(short) != short { self.arrange() } }

    pub fn set_layout(self: &Rc<Self>, layout: ImageLayout) { self.layout.set(layout); self.arrange() }

    pub fn select(self: &Rc<Self>, position: usize, active: bool) {
        self.selected.set(position); self.active.set(active);
        if active { self.root.add_css_class("active") } else { self.root.remove_css_class("active") }
        self.arrange();
        if active && let Some(id) = self.selected_id() {
            let at = (0..self.store.n_items()).find(|n| self.cells(*n).is_some_and(|c| c.items.iter().any(|i| i.id == id)));
            if let Some(at) = at { self.list.scroll_to(at, gtk::ListScrollFlags::NONE, None) }
        }
    }

    /// Where Up or Down leads from here.
    pub fn vertical(&self, down: bool) -> usize {
        let (items, now) = (self.items.borrow(), self.selected.get());
        if self.layout.get() == ImageLayout::Large {
            return if down { (now + 3).min(items.len().saturating_sub(1)) } else { now.saturating_sub(3) };
        }
        let Some(id) = items.get(now).map(|i| i.id) else { return now };
        let rows = grid_rows(&items);
        let Some((r, c)) = rows.iter().enumerate().find_map(|(r, row)| Some((r, row.iter().position(|i| i.id == id)?))) else { return now };
        let Some(next) = (if down { rows.get(r + 1) } else { r.checked_sub(1).map(|r| &rows[r]) }) else { return now };
        let id = next[c.min(next.len() - 1)].id;
        items.iter().position(|i| i.id == id).unwrap_or(now)
    }

    pub fn refresh_ages(&self) {
        for r in self.rows.borrow().values() { for t in &r.tiles { if let Some(i) = &*t.item.borrow() { self.label(t, i) } } }
        self.show_big_text();
    }

    /// Files may have been moved or deleted since the last opening.
    pub fn check_files(self: &Rc<Self>) {
        self.files.borrow_mut().clear();
        let mut shown: Vec<Rc<Item>> = self.items.borrow().get(self.selected.get()).cloned().into_iter().collect();
        for r in self.rows.borrow().values() { shown.extend(r.tiles.iter().filter_map(|t| t.item.borrow().clone())) }
        for i in shown.iter().filter(|i| i.kind == Kind::Files) { self.look_up(i) }
    }
    pub fn forget_large_picture(&self) { self.big_picture.set_paintable(gdk::Paintable::NONE) }
    pub fn side_text(&self, id: i64) -> String {
        self.rows.borrow().values().flat_map(|r| r.tiles.clone()).find(|t| t.root.is_mapped() && t.item.borrow().as_ref().is_some_and(|i| i.id == id))
            .map(|t| t.side.text().into()).unwrap_or_default()
    }

    fn selected_id(&self) -> Option<i64> { self.items.borrow().get(self.selected.get()).map(|i| i.id) }
    fn cells(&self, n: u32) -> Option<Cells> { self.store.item(n).and_downcast::<Obj>().map(|o| o.borrow::<Cells>().clone()) }

    /// Rebuilds the rows, touching only those that differ.
    fn arrange(self: &Rc<Self>) {
        let (items, layout) = (self.items.borrow().clone(), self.layout.get());
        let selected = self.selected_id();
        let rows: Vec<Vec<Rc<Item>>> = match layout {
            ImageLayout::Grid => grid_rows(&items),
            ImageLayout::Large => items.iter().filter(|i| Some(i.id) != selected).cloned().collect::<Vec<_>>().chunks(3).map(<[_]>::to_vec).collect(),
        };
        let mark = selected.filter(|_| self.active.get() && layout == ImageLayout::Grid);
        let limit = if self.short.get() { SHORT } else { usize::MAX };
        let new: Vec<Cells> = rows.into_iter().take(limit).map(|items| Cells { selected: mark.filter(|s| items.iter().any(|i| i.id == *s)), items, layout }).collect();
        let old: Vec<Cells> = (0..self.store.n_items()).filter_map(|n| self.cells(n)).collect();
        let same_start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let same_end = old[same_start..].iter().rev().zip(new[same_start..].iter().rev()).take_while(|(a, b)| a == b).count();
        if same_start + same_end < old.len().max(new.len()) {
            let changed: Vec<Obj> = new[same_start..new.len() - same_end].iter().map(|c| Obj::new(c.clone())).collect();
            self.store.splice(same_start as u32, (old.len() - same_end - same_start) as u32, &changed);
        }
        let large = layout == ImageLayout::Large;
        self.big.set_visible(large && selected.is_some());
        self.big.set_vexpand(large);
        self.scroller.set_vexpand(!large);
        self.scroller.set_height_request(if large { STRIP } else { -1 });
        self.scroller.set_visible(!large || !new.is_empty());
        self.show_big();
    }

    fn show_big(self: &Rc<Self>) {
        let Some(item) = self.items.borrow().get(self.selected.get()).cloned() else { return };
        self.show_big_text();
        self.big_file.set_visible(item.kind == Kind::Files);
        self.load(&item);
        self.big_picture.set_paintable(self.textures.borrow().get(&item.id));
        if !self.big.is_visible() || item.kind != Kind::Image || !self.root.is_mapped() { return }
        let me = self.clone();
        glib::spawn_future_local(async move {
            // Holding an arrow key moves on before this, so only the picture that is stopped at gets decoded.
            glib::timeout_future(std::time::Duration::from_millis(60)).await;
            if me.selected_id() != Some(item.id) { return }
            if let Some(t) = full_picture(&me.service, item.id, 1600).await && me.selected_id() == Some(item.id) && me.root.is_mapped() {
                me.big_picture.set_paintable(Some(&t));
            }
        });
    }

    fn show_big_text(&self) {
        let Some(item) = self.items.borrow().get(self.selected.get()).cloned() else { return };
        self.big_name.set_text(&title(&item));
        self.big_file.set_text(if item.kind == Kind::Files { &item.preview } else { "" });
        let detail = if item.kind == Kind::Files { self.file_detail(&item) } else { format!("{} × {}", item.width, item.height) };
        self.big_side.set_text(&[detail, age(item.used_at)].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", "));
    }

    fn show_row(self: &Rc<Self>, row: &Row, cells: &Cells) {
        let large = cells.layout == ImageLayout::Large;
        let slots = if large { 3 } else if cells.items[0].kind == Kind::Files { 1 } else { 2 };
        row.root.set_spacing(if large { 4 } else { 14 });
        for (n, t) in row.tiles.iter().enumerate() {
            let item = cells.items.get(n);
            t.root.set_visible(n < slots);
            // An empty place keeps its width, so pictures stay the same size.
            t.root.set_opacity(if item.is_some() { 1.0 } else { 0.0 });
            t.item.replace(item.cloned());
            let Some(item) = item else { continue };
            let file = item.kind == Kind::Files;
            for (class, on) in [("file", file), ("selected", cells.selected == Some(item.id))] {
                if on { t.root.add_css_class(class) } else { t.root.remove_css_class(class) }
            }
            t.picture.set_visible(!file);
            t.picture.set_height_request(if large { SMALL } else { 171 });
            t.root.set_height_request(if large { SMALL } else { -1 });
            t.caption.set_visible(file || !large);
            t.caption.set_orientation(if large { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal });
            t.name.set_vexpand(large);
            t.name.set_yalign(if large { 0.0 } else { 0.5 });
            t.name.set_wrap(large);
            t.name.set_lines(if large { 4 } else { 1 });
            t.side.set_xalign(if large { 0.0 } else { 1.0 });
            self.label(t, item);
            if file { self.look_up(item) } else {
                t.picture.set_paintable(self.textures.borrow().get(&item.id));
                self.load(item);
            }
        }
    }

    fn label(&self, t: &Tile, item: &Item) {
        set_text(&t.name, &title(item));
        let detail = if item.kind == Kind::Files { self.file_detail(item) } else { String::new() };
        let pin = if item.pinned { "📌 " } else { "" };
        let side = if detail.is_empty() { age(item.used_at) } else { format!("{detail}, {}", age(item.used_at)) };
        set_text(&t.side, &format!("{pin}{side}"));
        if self.files.borrow().get(&item.id) == Some(&None) { t.root.add_css_class("missing") } else { t.root.remove_css_class("missing") }
    }

    fn file_detail(&self, item: &Item) -> String {
        match self.files.borrow().get(&item.id) {
            None => String::new(),
            Some(None) => tr("missing").into(),
            Some(Some(size)) => glib::format_size(*size).replace('\u{a0}', " "),
        }
    }

    /// The disk may be slow or remote, so this never waits on it.
    fn look_up(self: &Rc<Self>, item: &Rc<Item>) {
        if self.files.borrow().contains_key(&item.id) || !self.root.is_mapped() { return }
        let (me, id, paths) = (self.clone(), item.id, item.preview.clone());
        glib::spawn_future_local(async move {
            let sizes = gio::spawn_blocking(move || paths.lines().map(|p| std::fs::metadata(p).ok().map(|m| m.len())).sum::<Option<u64>>()).await;
            if let Ok(size) = sizes { me.files.borrow_mut().insert(id, size); me.refresh_ages() }
        });
    }

    fn load(self: &Rc<Self>, item: &Rc<Item>) {
        if item.kind != Kind::Image || self.textures.borrow().contains_key(&item.id) { return }
        let (me, id, path) = (self.clone(), item.id, self.service.thumbnail_path(item.id));
        glib::spawn_future_local(async move {
            let Ok(Some(t)) = gio::spawn_blocking(move || gdk::Texture::from_filename(path).ok()).await else { return };
            for r in me.rows.borrow().values() {
                for tile in &r.tiles { if tile.item.borrow().as_ref().is_some_and(|i| i.id == id) { tile.picture.set_paintable(Some(&t)) } }
            }
            if me.selected_id() == Some(id) && me.big_picture.paintable().is_none() { me.big_picture.set_paintable(Some(&t)) }
            me.textures.borrow_mut().insert(id, t);
            me.drop_unused_textures();
        });
    }

    fn drop_unused_textures(&self) {
        if self.textures.borrow().len() <= KEEP { return }
        let mut wanted: Vec<i64> = self.items.borrow().iter().take(8).map(|i| i.id).collect();
        for r in self.rows.borrow().values() { wanted.extend(r.tiles.iter().filter_map(|t| t.item.borrow().as_ref().map(|i| i.id))) }
        self.textures.borrow_mut().retain(|id, _| wanted.contains(id));
    }

    pub fn shows_whole(&self, id: i64) -> bool {
        if self.layout.get() == ImageLayout::Large && self.selected_id() == Some(id) { return self.big.is_mapped() }
        let rows = self.rows.borrow();
        let Some(t) = rows.values().flat_map(|r| &r.tiles).find(|t| t.root.is_mapped() && t.item.borrow().as_ref().is_some_and(|i| i.id == id)) else { return false };
        t.root.compute_bounds(&self.scroller).is_some_and(|b| b.y() >= 0.0 && b.y() + b.height() <= self.scroller.height() as f32)
    }
}

/// Decoded off the main thread, because a photo can take a tenth of a second.
pub async fn full_picture(service: &Rc<Service>, id: i64, max: u32) -> Option<gdk::Texture> {
    let content = service.content(id).await?;
    let p = gio::spawn_blocking(move || decode_scaled(content.image()?.1, max).ok()).await.ok()??.0;
    Some(gdk::MemoryTexture::new(p.width as i32, p.height as i32, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(p.rgba), p.width as usize * 4).upcast())
}

/// Pictures go two by two, files have a row of their own. A picture may move up past a file to fill a pair.
fn grid_rows(items: &[Rc<Item>]) -> Vec<Vec<Rc<Item>>> {
    let mut rows: Vec<Vec<Rc<Item>>> = vec![];
    let mut half: Option<usize> = None;
    for i in items {
        match half {
            Some(r) if i.kind == Kind::Image => { rows[r].push(i.clone()); half = None }
            _ => { rows.push(vec![i.clone()]); if i.kind == Kind::Image { half = Some(rows.len() - 1) } }
        }
    }
    rows
}

fn title(i: &Item) -> String {
    if i.kind == Kind::Files {
        let mut paths = i.preview.lines();
        let first = paths.next().unwrap_or_default().trim_end_matches('/');
        let name = first.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or(first);
        let more = paths.count();
        return if more > 0 { format!("{name} +{more}") } else { name.into() };
    }
    i.source_app.as_deref().and_then(app_name).unwrap_or_else(|| tr("Image").into())
}

/// "org.gnome.TextEditor.desktop" becomes "TextEditor", "firefox_firefox.desktop" becomes "Firefox".
fn app_name(id: &str) -> Option<String> {
    let last = id.trim_end_matches(".desktop").rsplit(['.', '_']).next()?.replace('-', " ");
    let mut c = last.chars();
    Some(c.next()?.to_uppercase().chain(c).collect())
}

impl Row {
    fn new(pick: &Rc<dyn Fn(i64)>) -> Self {
        let root = gtk::Box::builder().homogeneous(true).css_classes(["cells"]).build();
        let tiles = std::array::from_fn(|_| { let t = Tile::new(pick.clone()); root.append(&t.root); t });
        Row { root, tiles }
    }
}

impl Tile {
    fn new(pick: Rc<dyn Fn(i64)>) -> Rc<Self> {
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).css_classes(["tile"]).build();
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).overflow(gtk::Overflow::Hidden).css_classes(["picture"]).build();
        let name = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).wrap_mode(pango::WrapMode::WordChar).css_classes(["name"]).build();
        let side = gtk::Label::builder().css_classes(["age"]).build();
        let caption = gtk::Box::builder().spacing(8).vexpand(true).css_classes(["caption"]).build();
        caption.append(&name); caption.append(&side);
        root.append(&picture); root.append(&caption);
        let t = Rc::new(Tile { root, picture, caption, name, side, item: RefCell::default() });
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(&t);
        click.connect_released(move |_, _, _, _| {
            let id = weak.upgrade().and_then(|t| t.item.borrow().as_ref().map(|i| i.id));
            if let Some(id) = id { pick(id) }
        });
        t.root.add_controller(click);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(id: i64, kind: Kind, preview: &str) -> Rc<Item> {
        Rc::new(Item { id, kind, preview: preview.into(), size: 1, used_at: 0, pinned: false, source_app: None, width: 1, height: 1, seq: id })
    }
    #[test]
    fn pictures_pair_up_and_files_stand_alone() {
        let k = [Kind::Image, Kind::Files, Kind::Image, Kind::Image];
        let items: Vec<_> = k.iter().enumerate().map(|(n, k)| item(n as i64, *k, "/a/b")).collect();
        let ids: Vec<Vec<i64>> = grid_rows(&items).iter().map(|r| r.iter().map(|i| i.id).collect()).collect();
        assert_eq!(ids, [vec![0, 2], vec![1], vec![3]]);
    }
    #[test]
    fn titles_say_what_it_is() {
        assert_eq!(title(&item(1, Kind::Files, "/home/a/bao gia.pdf\n/x/y")), "bao gia.pdf +1");
        assert_eq!(title(&item(1, Kind::Files, "/home/a/dir/")), "dir");
        assert_eq!(app_name("org.gnome.TextEditor.desktop").unwrap(), "TextEditor");
        assert_eq!(app_name("firefox_firefox.desktop").unwrap(), "Firefox");
        assert_eq!(app_name("google-chrome.desktop").unwrap(), "Google chrome");
    }
}
