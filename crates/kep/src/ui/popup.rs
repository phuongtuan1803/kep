//! The history window. It is built once and then only shown and hidden.

use super::image_column::{ImageColumn, ImageLayout, full_picture};
use super::look::{self, ColorMode};
use super::text_column::TextColumn;
use crate::clip;
use crate::config::Config;
use crate::i18n::{tr, tr1};
use crate::service::{Health, Service};
use gtk::{gdk, gio, glib, pango, prelude::*};
use kep_core::content::Kind;
use kep_core::store::Item;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Column { Texts, Images }

const WIDTH: i32 = 940;
const HEIGHT: i32 = 600;
const PREVIEW_CHARS: usize = 20_000;

pub struct Popup {
    window: gtk::Window,
    service: Rc<Service>,
    entry: gtk::Text,
    columns: gtk::Box,
    texts: TextColumn,
    images: Rc<ImageColumn>,
    notice: gtk::Box, notice_text: gtk::Label, undo: gtk::Button,
    empty: gtk::Label,
    preview: gtk::Stack, preview_text: gtk::Label, preview_picture: gtk::Picture,
    count: gtk::Label,
    /// What each column shows now, after filtering.
    left: RefCell<Vec<Rc<Item>>>,
    right: RefCell<Vec<Rc<Item>>>,
    column: Cell<Column>,
    at: Cell<(usize, usize)>,
    composing: Cell<bool>,
    warm: Cell<bool>,
    complete: Cell<bool>,
    picked: Cell<bool>,
    opened: Cell<u32>,
    deleted: Cell<Option<i64>>,
    /// Things to say once, until the popup closes.
    told: RefCell<Option<String>>,
    color: Cell<ColorMode>,
    desktop: Option<gio::Settings>,
    open_settings: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Popup {
    pub fn new(app: &gtk::Application, service: Rc<Service>, config: &Rc<Config>) -> Rc<Self> {
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("style.css"));
        if let Some(d) = gdk::Display::default() { gtk::style_context_add_provider_for_display(&d, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION) }

        let entry = gtk::Text::builder().placeholder_text(tr("Search history")).hexpand(true).build();
        let search = gtk::Box::builder().css_classes(["search"]).build();
        search.append(&gtk::Image::from_icon_name("system-search-symbolic"));
        search.append(&entry);

        let notice_text = gtk::Label::builder().xalign(0.0).hexpand(true).wrap(true).build();
        let undo = gtk::Button::builder().label(tr("Undo")).focusable(false).build();
        let notice = gtk::Box::builder().css_classes(["notice"]).visible(false).build();
        notice.append(&notice_text); notice.append(&undo);

        let me = Rc::new_cyclic(|weak: &std::rc::Weak<Popup>| {
            let w = weak.clone();
            let pick: Rc<dyn Fn(i64)> = Rc::new(move |id| if let Some(me) = w.upgrade() { me.pick(id, false) });
            let texts = TextColumn::new(pick.clone());
            let images = ImageColumn::new(service.clone(), pick);
            let columns = gtk::Box::builder().vexpand(true).css_classes(["columns"]).build();
            columns.append(&texts.root); columns.append(&images.root);
            let empty = gtk::Label::builder().css_classes(["empty"]).can_target(false).visible(false).build();
            let preview_text = gtk::Label::builder().xalign(0.0).yalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).build();
            let preview_picture = gtk::Picture::builder().content_fit(gtk::ContentFit::ScaleDown).can_shrink(true).build();
            let preview = gtk::Stack::builder().visible(false).css_classes(["preview"]).build();
            preview.add_named(&gtk::ScrolledWindow::builder().child(&preview_text).hscrollbar_policy(gtk::PolicyType::Never).build(), Some("text"));
            preview.add_named(&preview_picture, Some("picture"));
            let middle = gtk::Overlay::builder().child(&columns).vexpand(true).build();
            middle.add_overlay(&empty); middle.add_overlay(&preview);

            let foot = gtk::Box::builder().css_classes(["foot"]).build();
            for (key, does) in [("Enter", tr("Paste")), ("Shift Enter", tr("Paste as plain text")), ("Space", tr("Large view"))] {
                foot.append(&gtk::Label::builder().label(key).css_classes(["key"]).build());
                foot.append(&gtk::Label::builder().label(does).css_classes(["does"]).build());
            }
            let count = gtk::Label::builder().hexpand(true).xalign(1.0).css_classes(["age"]).build();
            foot.append(&count);
            let gear = gtk::Button::builder().icon_name("emblem-system-symbolic").tooltip_text(tr("Settings (Ctrl+,)")).focusable(false).css_classes(["gear"]).build();
            gear.update_property(&[gtk::accessible::Property::Label(tr("Settings"))]);
            let w = weak.clone();
            gear.connect_clicked(move |_| if let Some(me) = w.upgrade() { me.settings() });
            foot.append(&gear);

            let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
            root.append(&search); root.append(&notice); root.append(&middle); root.append(&foot);
            let window = gtk::Window::builder().application(app).title("Kep").decorated(false).resizable(false)
                .default_width(WIDTH).default_height(HEIGHT).hide_on_close(true).child(&root).css_classes(["kep"]).build();
            window.set_size_request(WIDTH, HEIGHT);
            Popup {
                window, service, entry, columns, texts, images, notice, notice_text, undo, empty, preview, preview_text, preview_picture, count,
                left: RefCell::default(), right: RefCell::default(), column: Cell::new(Column::Texts), at: Cell::new((0, 0)),
                composing: Cell::new(false), warm: Cell::new(false), complete: Cell::new(false), picked: Cell::new(false), opened: Cell::new(0), deleted: Cell::new(None), told: RefCell::default(),
                color: Cell::new(ColorMode::System), desktop: look::desktop(), open_settings: RefCell::default(),
            }
        });
        me.connect();
        me.set_look(config.color(), config.images());
        let (w, c) = (Rc::downgrade(&me), config.clone());
        config.on_change(move |key| if matches!(key, "color" | "image-column") && let Some(me) = w.upgrade() { me.set_look(c.color(), c.images()) });
        me
    }

    fn connect(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.service.on_change(move || if let Some(me) = w.upgrade() { me.on_change() });
        let w = Rc::downgrade(self);
        self.entry.connect_changed(move |_| if let Some(me) = w.upgrade() && me.window.is_visible() { me.close_preview(); me.fill(); me.go_to_first() });
        let w = Rc::downgrade(self);
        self.entry.connect_preedit_changed(move |_, text| if let Some(me) = w.upgrade() { me.composing.set(!text.is_empty()) });
        let w = Rc::downgrade(self);
        self.undo.connect_clicked(move |_| if let Some(me) = w.upgrade() { me.remedy() });
        let w = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |win| if !win.is_active() && win.is_visible() && let Some(me) = w.upgrade() { me.hide() });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, mods| match w.upgrade() { Some(me) => me.on_key(key, mods), None => glib::Propagation::Proceed });
        let w = Rc::downgrade(self);
        keys.connect_key_released(move |_, key, _, _| if key == gdk::Key::space && let Some(me) = w.upgrade() { me.close_preview() });
        self.window.add_controller(keys);
        if let Some(d) = &self.desktop {
            let w = Rc::downgrade(self);
            d.connect_changed(Some("color-scheme"), move |_, _| if let Some(me) = w.upgrade() { me.apply_color() });
        }
    }

    pub fn set_look(self: &Rc<Self>, color: ColorMode, images: ImageLayout) {
        self.color.set(color);
        self.apply_color();
        let large = images == ImageLayout::Large;
        if large { self.window.add_css_class("large") } else { self.window.remove_css_class("large") }
        self.texts.root.set_width_request(if large { 350 } else { 430 });
        self.texts.set_lines(if large { 1 } else { 2 });
        self.images.set_layout(images);
    }

    fn apply_color(&self) { look::apply(&self.window, self.color.get(), self.desktop.as_ref()) }

    pub fn on_settings(&self, f: impl Fn() + 'static) { self.open_settings.replace(Some(Rc::new(f))); }

    fn settings(self: &Rc<Self>) {
        self.hide();
        let open = self.open_settings.borrow().clone();
        if let Some(open) = open { open() }
    }

    /// Does the slow first-time work of drawing before anyone waits for it: the graphics setup, fonts, icons and shaders.
    fn warm_up(&self) {
        gtk::prelude::WidgetExt::realize(&self.window);
        let Some(renderer) = self.window.renderer() else { return };
        let snapshot = gtk::Snapshot::new();
        let area = gtk::graphene::Rect::new(0.0, 0.0, 400.0, 300.0);
        let round = gtk::gsk::RoundedRect::from_rect(area, 8.0);
        let (white, green, grey) = (gdk::RGBA::WHITE, gdk::RGBA::new(0.06, 0.43, 0.34, 1.0), gdk::RGBA::new(0.1, 0.1, 0.1, 0.7));
        let icon = self.entry.display();
        let icon = gtk::IconTheme::for_display(&icon).lookup_icon("system-search-symbolic", &[], 18, 1, gtk::TextDirection::Ltr, gtk::IconLookupFlags::PRELOAD);
        let photo = gdk::MemoryTexture::new(2, 1, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_static(&[0, 0, 0, 255, 9, 9, 9, 255]), 8);
        let letters = "aăâbcdđeêghiklmnoôơpqrstuưvxyzfjw ABCDĐEGHIKLMNOPQRSTUVXYZ 0123456789 áàảãạ éèẻẽẹ íìỉĩị óòỏõọ úùủũụ ấầẩẫậ ếềểễệ ốồổỗộ ớờởỡợ ứừửữự .,:;/-_=+*#(){}<>";
        let draw = |s: &gtk::Snapshot| {
            s.append_color(&white, &area);
            s.append_outset_shadow(&round, &green, 0.0, 0.0, 5.0, 0.0);
            s.append_border(&round, &[1.0, 0.0, 0.0, 0.0], &[grey, grey, grey, grey]);
            s.append_border(&round, &[3.0; 4], &[green; 4]);
            for (font, color) in [("", grey), ("monospace 10", green)] {
                let layout = self.entry.create_pango_layout(Some(letters));
                if !font.is_empty() { layout.set_font_description(Some(&pango::FontDescription::from_string(font))) }
                s.append_layout(&layout, &color);
            }
            icon.snapshot_symbolic(s, 18.0, 18.0, &[grey]);
            s.push_opacity(0.7); icon.snapshot_symbolic(s, 18.0, 18.0, &[green]); s.pop();
            s.push_rounded_clip(&round);
            s.append_color(&green, &area);
            s.append_scaled_texture(&photo, gtk::gsk::ScalingFilter::Linear, &area);
            s.append_texture(&photo, &area);
            s.pop();
        };
        draw(&snapshot);
        // Drawing inside a clip uses other shaders than drawing outside one.
        snapshot.push_clip(&gtk::graphene::Rect::new(3.0, 3.0, 200.0, 200.0)); draw(&snapshot); snapshot.pop();
        snapshot.push_rounded_clip(&round); draw(&snapshot); snapshot.pop();
        if let Some(node) = snapshot.to_node() { renderer.render_texture(node, None); }
    }

    /// `from_shell` means that the extension already expects the window.
    pub fn toggle(self: &Rc<Self>, from_shell: bool) {
        if self.window.is_visible() { return self.hide() }
        if from_shell { return self.show() }
        let me = self.clone();
        glib::spawn_future_local(async move { me.service.window_ready().await; me.show() });
    }

    fn show(self: &Rc<Self>) {
        if self.window.is_visible() { return }
        self.picked.set(false);
        // The lists and the selection were made ready when the popup closed or the history changed.
        self.collect_told();
        self.update_notice();
        self.refresh_ages();
        self.entry.grab_focus();
        self.window.present();
        let w = Rc::downgrade(self);
        let opened = self.opened.get() + 1;
        self.opened.set(opened);
        glib::timeout_add_seconds_local(30, move || {
            let Some(me) = w.upgrade().filter(|me| me.opened.get() == opened && me.window.is_visible()) else { return glib::ControlFlow::Break };
            me.refresh_ages();
            glib::ControlFlow::Continue
        });
        // What the first frame does not need: the rest of the lists, file sizes and the large picture.
        let me = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(40), move || if me.window.is_visible() { me.complete() });
    }

    fn complete(self: &Rc<Self>) {
        if self.complete.replace(true) { return }
        self.texts.set_short(false);
        self.images.set_short(false);
        self.images.check_files();
    }

    fn hide(self: &Rc<Self>) {
        self.close_preview();
        self.deleted.set(None);
        self.told.replace(None);
        self.window.set_visible(false);
        self.images.forget_large_picture();
        self.complete.set(false);
        self.entry.set_text("");
        self.fill();
        self.go_to_first();
        self.texts.set_short(true);
        self.images.set_short(true);
    }

    fn on_change(self: &Rc<Self>) {
        // While hidden the lists are kept ready, so that opening has nothing left to do.
        let keep = self.window.is_visible().then(|| self.selected()).flatten().map(|i| i.id);
        self.fill();
        if !self.warm.get() && !self.service.snapshot().is_empty() {
            self.warm.set(true);
            let me = self.clone();
            glib::idle_add_local_once(move || me.warm_up());
        }
        match keep { Some(id) if self.go_to(id) => {} Some(_) => self.clamp(), None => self.go_to_first() }
        if self.window.is_visible() { self.collect_told() }
        self.update_notice();
    }

    /// Puts the items that match the search into the two columns.
    fn fill(self: &Rc<Self>) {
        let (all, query) = (self.service.snapshot(), self.entry.text());
        let hits = (!query.trim().is_empty()).then(|| self.service.find(&query));
        let (mut left, mut right) = (vec![], vec![]);
        for i in all.iter().filter(|i| hits.as_ref().is_none_or(|h| h.contains(&i.id))) {
            if matches!(i.kind, Kind::Image | Kind::Files) { right.push(Rc::new(i.clone())) } else { left.push(Rc::new(i.clone())) }
        }
        let shown = left.len() + right.len();
        self.count.set_text(&if shown == 1 { tr("1 item").to_string() } else { tr1("{} items", shown) });
        self.empty.set_visible(shown == 0);
        self.empty.set_text(if all.is_empty() { tr("Nothing copied yet. Copy something and it appears here.") } else { tr("No results") });
        self.columns.set_opacity(if shown == 0 { 0.0 } else { 1.0 });
        self.texts.root.set_visible(!left.is_empty());
        self.texts.root.set_hexpand(right.is_empty());
        self.images.root.set_visible(!right.is_empty());
        if *self.left.borrow() != left { self.texts.set_items(&left); self.left.replace(left); }
        if *self.right.borrow() != right { self.images.set_items(right.clone()); self.right.replace(right); }
    }

    /// The most recently used item, whichever column it is in.
    fn go_to_first(self: &Rc<Self>) {
        let newest = self.left.borrow().iter().chain(self.right.borrow().iter()).max_by_key(|i| i.seq).map(|i| i.id);
        self.at.set((0, 0));
        if let Some(id) = newest { self.go_to(id); }
    }

    fn go_to(self: &Rc<Self>, id: i64) -> bool {
        let find = |v: &RefCell<Vec<Rc<Item>>>| v.borrow().iter().position(|i| i.id == id);
        let (left, right) = (find(&self.left), find(&self.right));
        let (l, r) = self.at.get();
        match (left, right) {
            (Some(p), _) => { self.column.set(Column::Texts); self.at.set((p, r)) }
            (_, Some(p)) => { self.column.set(Column::Images); self.at.set((l, p)) }
            _ => return false,
        }
        self.select();
        true
    }

    /// Keeps the selection inside the lists after something went away.
    fn clamp(self: &Rc<Self>) {
        let (nl, nr) = (self.left.borrow().len(), self.right.borrow().len());
        let (l, r) = self.at.get();
        self.at.set((l.min(nl.saturating_sub(1)), r.min(nr.saturating_sub(1))));
        if self.column.get() == Column::Texts && nl == 0 && nr > 0 { self.column.set(Column::Images) }
        if self.column.get() == Column::Images && nr == 0 && nl > 0 { self.column.set(Column::Texts) }
        self.select();
    }

    fn select(self: &Rc<Self>) {
        let (l, r) = self.at.get();
        let texts = self.column.get() == Column::Texts;
        if texts { self.texts.root.add_css_class("active") } else { self.texts.root.remove_css_class("active") }
        self.texts.select(l);
        self.images.select(r, !texts);
    }

    fn selected(&self) -> Option<Rc<Item>> {
        let (l, r) = self.at.get();
        match self.column.get() { Column::Texts => self.left.borrow().get(l).cloned(), Column::Images => self.right.borrow().get(r).cloned() }
    }

    fn move_by(self: &Rc<Self>, down: bool) {
        let (l, r) = self.at.get();
        match self.column.get() {
            Column::Texts => self.at.set((if down { (l + 1).min(self.left.borrow().len().saturating_sub(1)) } else { l.saturating_sub(1) }, r)),
            Column::Images => self.at.set((l, self.images.vertical(down))),
        }
        self.select();
    }

    fn move_sideways(self: &Rc<Self>, right: bool) {
        let (l, r) = self.at.get();
        match (self.column.get(), right) {
            (Column::Texts, true) => return self.other_column(),
            (Column::Texts, false) => return,
            (Column::Images, true) => self.at.set((l, (r + 1).min(self.right.borrow().len().saturating_sub(1)))),
            // Left from the first picture goes back to the texts.
            (Column::Images, false) if r == 0 => return self.other_column(),
            (Column::Images, false) => self.at.set((l, r - 1)),
        }
        self.select();
    }

    fn other_column(self: &Rc<Self>) {
        let (to, empty) = match self.column.get() {
            Column::Texts => (Column::Images, self.right.borrow().is_empty()),
            Column::Images => (Column::Texts, self.left.borrow().is_empty()),
        };
        if !empty { self.column.set(to); self.select() }
    }

    fn on_key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        use gdk::Key;
        // An input method that is still building a word needs these keys itself.
        if self.composing.get() { return glib::Propagation::Proceed }
        // A key can come before the lists are complete.
        self.complete();
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        if ctrl && key == gdk::Key::comma { self.settings(); return glib::Propagation::Stop }
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        let searching = !self.entry.text().is_empty();
        match key {
            Key::Escape if searching => self.entry.set_text(""),
            Key::Escape => self.hide(),
            Key::Up | Key::KP_Up => self.move_by(false),
            Key::Down | Key::KP_Down => self.move_by(true),
            Key::Left | Key::KP_Left if !searching => self.move_sideways(false),
            Key::Right | Key::KP_Right if !searching => self.move_sideways(true),
            Key::Tab | Key::ISO_Left_Tab => self.other_column(),
            Key::Return | Key::KP_Enter | Key::ISO_Enter => if let Some(i) = self.selected() { self.pick(i.id, shift) },
            Key::space if !searching => self.open_preview(),
            Key::p | Key::P if ctrl => if let Some(i) = self.selected() { self.service.set_pinned(i.id, !i.pinned) },
            Key::z | Key::Z if ctrl && self.deleted.get().is_some() => self.undo_delete(),
            Key::Delete | Key::KP_Delete if shift => if let Some(i) = self.selected() { self.delete(i.id) },
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    fn delete(self: &Rc<Self>, id: i64) {
        self.deleted.set(Some(id));
        self.service.delete(id);
        self.update_notice();
    }

    fn undo_delete(self: &Rc<Self>) {
        if let Some(id) = self.deleted.take() { self.service.undo_delete(id) }
        self.update_notice();
    }

    fn pick(self: &Rc<Self>, id: i64, plain: bool) {
        // A second Enter or click while the first is on its way must not paste twice.
        if self.picked.replace(true) { return }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let Some(content) = me.service.content(id).await else { me.picked.set(false); return };
            let content = if plain { clip::plain(&content).unwrap_or(content) } else { content }.for_paste();
            me.service.own_write(&content);
            // Taken while the popup still has the focus: Wayland refuses it afterwards.
            clip::put(&content);
            // The paste request goes another way and must not overtake this.
            gtk::prelude::WidgetExt::display(&me.window).sync();
            me.service.touch(id);
            me.hide();
            me.service.paste().await;
        });
    }

    fn open_preview(self: &Rc<Self>) {
        if self.preview.is_visible() { return }
        let Some(item) = self.selected() else { return };
        let me = self.clone();
        self.preview_text.set_text(&item.preview);
        self.preview_picture.set_paintable(gdk::Paintable::NONE);
        self.preview.set_visible_child_name(if item.kind == Kind::Image { "picture" } else { "text" });
        if matches!(item.kind, Kind::Code) { self.preview_text.add_css_class("code") } else { self.preview_text.remove_css_class("code") }
        self.preview.set_visible(true);
        glib::spawn_future_local(async move {
            if item.kind == Kind::Image {
                if let Some(t) = full_picture(&me.service, item.id, 1800).await && me.preview.is_visible() { me.preview_picture.set_paintable(Some(&t)) }
            } else if let Some(text) = me.service.content(item.id).await.and_then(|c| c.plain_text()) && me.preview.is_visible() {
                let cut = text.char_indices().nth(PREVIEW_CHARS).map(|(i, _)| i);
                me.preview_text.set_text(&match cut { Some(i) => format!("{}…", &text[..i]), None => text });
            }
        });
    }

    fn close_preview(&self) {
        if !self.preview.is_visible() { return }
        self.preview.set_visible(false);
        self.preview_text.set_text("");
        self.preview_picture.set_paintable(gdk::Paintable::NONE);
    }

    fn refresh_ages(&self) { self.texts.refresh_ages(); self.images.refresh_ages() }

    fn collect_told(&self) {
        if let Some(p) = self.service.take_moved_to() { self.told.replace(Some(tr1("The old history was damaged. It was moved to {}", p.display()))); }
        if self.service.take_skipped_too_large() { self.told.replace(Some(tr("The last copy was over 50 MB and was not saved.").into())); }
    }

    /// The button in the notice does what the notice is about.
    fn remedy(self: &Rc<Self>) {
        if self.deleted.get().is_some() { return self.undo_delete() }
        if self.service.health() == Health::Paused { self.service.set_paused(false) } else { self.settings() }
    }

    fn update_notice(&self) {
        let health = self.service.health();
        let problem = problem(&health);
        let deleted = self.deleted.get().map(|_| tr("Item deleted").to_string());
        let told = self.told.borrow().clone();
        let button = if deleted.is_some() { Some(tr("Undo")) } else if told.is_some() { None } else {
            match health { Health::Paused => Some(tr("Resume")), Health::ExtensionOff => Some(tr("Settings")), _ => None }
        };
        self.undo.set_visible(button.is_some());
        self.undo.set_label(button.unwrap_or_default());
        let text = deleted.or(told).or(problem);
        self.notice.set_visible(text.is_some());
        self.notice_text.set_text(&text.unwrap_or_default());
    }

    pub fn pick_selected(self: &Rc<Self>) { if let Some(i) = self.selected() { self.pick(i.id, false) } }

    /// For the end-to-end tests.
    pub fn state(&self) -> Vec<(String, String)> {
        let sel = self.selected();
        let id = sel.as_ref().map_or(0, |i| i.id);
        let whole = match self.column.get() { Column::Texts => self.texts.shows_whole(id), Column::Images => self.images.shows_whole(id) };
        let list = |v: &RefCell<Vec<Rc<Item>>>| v.borrow().iter().take(20).map(|i| i.preview.chars().take(40).collect::<String>()).collect::<Vec<_>>().join("|");
        [("visible", self.window.is_visible().to_string()), ("active", self.window.is_active().to_string()),
         ("column", format!("{:?}", self.column.get())), ("selected", id.to_string()),
         ("text", sel.map_or(String::new(), |i| i.preview.clone())), ("whole", whole.to_string()), ("query", self.entry.text().into()),
         ("left", list(&self.left)), ("right", list(&self.right)), ("nleft", self.left.borrow().len().to_string()), ("nright", self.right.borrow().len().to_string()),
         ("widths", format!("{},{}", if self.texts.root.is_visible() { self.texts.root.width() } else { 0 }, if self.images.root.is_visible() { self.images.root.width() } else { 0 })),
         ("notice", if self.notice.is_visible() { self.notice_text.text().into() } else { String::new() }), ("empty", if self.empty.is_visible() { self.empty.text().into() } else { String::new() }),
         ("preview", if self.preview.is_visible() { self.preview_text.text().into() } else { String::new() }), ("previewing", self.preview.is_visible().to_string()),
         ("picture", self.preview_picture.paintable().map_or(0, |p| p.intrinsic_width()).to_string()), ("side", self.images.side_text(id)),
         ("rows", self.texts.row_count().to_string()),
         ("dark", self.window.has_css_class("dark").to_string())].map(|(k, v)| (k.to_string(), v)).to_vec()
    }
}

/// What is wrong and what to do about it.
pub fn problem(h: &Health) -> Option<String> {
    Some(match h {
        Health::Ok => return None,
        Health::Paused => tr("Paused. New copies are not saved.").into(),
        Health::ExtensionMissing => tr("New copies are not saved, because GNOME has not loaded the Kep extension. Log out and in once. If that does not help, install Kep again.").into(),
        Health::ExtensionOff => tr("Kep is off. New copies are not saved. Turn it on in the settings.").into(),
        Health::Unsupported => tr("This version of GNOME is not supported yet. New copies are not saved. Look for an update of Kep.").into(),
        Health::WrongVersion { .. } => tr("Kep was updated. Log out and in again to finish.").into(),
        Health::DiskFull => tr("The disk is full. New copies are not saved. Free some space, then copy again.").into(),
        Health::StoreFailed(why) => tr1("The history cannot be used: {}", why),
    })
}
