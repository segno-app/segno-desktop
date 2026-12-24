//! A cover: rounded, with a hairline, loaded in the size that belongs to its place. `GtkPicture` can neither load late nor keep
//! the old picture until the next one is ready.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
use segno_client::api::Cover;

use super::marks::{self, LARGE};
use crate::{
    pictures::{Picture, Pictures},
    theme::neutral,
    thing::Thing,
};

/// So long nothing stands where a cover is still missing. Then a plate does, and it does not move.
const PLATE_AFTER: i64 = 250;
/// How long a plate or a late cover takes to come in.
const ARRIVES: i64 = 150;
/// How long a cover takes to follow another one at the same place.
const FOLLOWS: i64 = 200;
/// A cover that was here faster than this was never missing.
const AT_ONCE: i64 = 50;
/// Late covers come in together, in steps of this length.
const STEP: i64 = 100;

fn now() -> i64 {
    glib::monotonic_time() / 1000
}

/// How far something is that began at `from`, from 0 to 1.
fn eased(from: i64, takes: i64) -> f32 {
    let part = ((now() - from) as f32 / takes as f32).clamp(0.0, 1.0);
    1.0 - (1.0 - part).powi(3)
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct CoverView {
        pub pictures: OnceCell<Rc<Pictures>>,
        pub picture: Cell<Picture>,
        pub cover: RefCell<Option<Cover>>,
        pub texture: RefCell<Option<gdk::Texture>>,
        /// Whose picture `texture` is.
        pub shown: RefCell<Option<String>>,
        /// What is loaded or on its way: the cover's id and the size.
        pub asked: RefCell<Option<(String, u32)>>,
        pub loading: RefCell<Option<glib::JoinHandle<()>>>,
        pub round: Cell<bool>,
        /// Without corners, hairline and shadow.
        pub plain: Cell<bool>,
        pub lifted: Cell<bool>,
        /// 0: as wide as the layout says.
        pub side: Cell<i32>,
        pub symbol: gtk::Image,
        /// Since when nothing is there, in milliseconds.
        pub missing: Cell<i64>,
        /// When the picture began to come in, how long that takes, and over which one.
        pub arrives: Cell<Option<(i64, i64)>>,
        pub before: RefCell<Option<gdk::Texture>>,
        pub is_ticking: Cell<bool>,
        /// One cover follows the other softly, and the old one waits for it.
        pub follows: Cell<bool>,
        /// It is on its way to or from this place.
        pub away: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CoverView {
        const NAME: &'static str = "SegnoCover";
        type Type = super::CoverView;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for CoverView {
        fn constructed(&self) {
            self.parent_constructed();
            self.symbol.set_parent(&*self.obj());
            self.symbol.add_css_class("dim-label");
            self.obj().set_accessible_role(gtk::AccessibleRole::Presentation);
        }

        fn dispose(&self) {
            self.stop();
            self.symbol.unparent();
        }
    }

    impl WidgetImpl for CoverView {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            if self.side.get() > 0 {
                return (self.side.get(), self.side.get(), -1, -1);
            }
            // As high as it is wide.
            let size = if orientation == gtk::Orientation::Vertical { for_size.max(0) } else { 0 };
            (size, size, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let side = width.min(height);
            self.symbol.set_pixel_size((side * 36 / 100).max(12));
            self.symbol.measure(gtk::Orientation::Horizontal, -1);
            self.symbol.allocate(width, height, baseline, None);
            // GTK leaves this to a widget without a layout manager: an open menu keeps its first size otherwise.
            let mut child = self.obj().first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                _ = widget.downcast::<gtk::Popover>().map(|menu| menu.present());
            }
            self.load();
        }

        fn map(&self) {
            self.parent_map();
            self.load();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if self.away.get() {
                return;
            }
            let (width, height) = (self.obj().width() as f32, self.obj().height() as f32);
            let area = graphene::Rect::new(0.0, 0.0, width, height);
            let radius = if self.round.get() { width / 2.0 } else { self.radius() };
            let outline = gsk::RoundedRect::from_rect(area, radius);
            let texture = self.texture.borrow();
            let plain = self.plain.get() && texture.is_some();
            let arrived = match (&*texture, self.arrives.get()) {
                (None, _) => 0.0,
                (Some(_), None) => 1.0,
                (Some(_), Some((from, takes))) => eased(from, takes),
            };
            let plate = if self.cover.borrow().is_none() {
                1.0
            } else if arrived < 1.0 && self.before.borrow().is_none() {
                eased(self.missing.get() + PLATE_AFTER, ARRIVES)
            } else {
                0.0
            };
            let seen = if self.before.borrow().is_some() { 1.0 } else { f32::max(arrived, plate) };
            if seen <= 0.0 {
                return;
            }
            if seen < 1.0 {
                snapshot.push_opacity(f64::from(seen));
            }
            if self.lifted.get() && !plain {
                snapshot.append_outset_shadow(&outline, &neutral::SHADOW, 0.0, 6.0, 0.0, 22.0);
            }
            if !plain {
                snapshot.push_rounded_clip(&outline);
            }
            match self.before.borrow().as_ref().filter(|_| arrived < 1.0) {
                Some(before) => self.draw(snapshot, before),
                None if plate > 0.0 => snapshot.append_color(&neutral::PLATE, &area),
                None => {}
            }
            if let Some(texture) = &*texture {
                let part = arrived / seen;
                if part < 1.0 {
                    snapshot.push_opacity(f64::from(part));
                }
                self.draw(snapshot, texture);
                if part < 1.0 {
                    snapshot.pop();
                }
            }
            if !plain {
                snapshot.pop();
                snapshot.append_border(&outline, &[marks::edge(&*self.obj()); 4], &[neutral::HAIRLINE; 4]);
            }
            if self.symbol.is_visible() {
                self.obj().snapshot_child(&self.symbol, snapshot);
            }
            if seen < 1.0 {
                snapshot.pop();
            }
        }
    }

    impl CoverView {
        fn draw(&self, snapshot: &gtk::Snapshot, texture: &gdk::Texture) {
            let square = graphene::Rect::new(0.0, 0.0, self.obj().width() as f32, self.obj().height() as f32);
            draw_picture(snapshot, texture, &square, marks::edge(&*self.obj()));
        }

        /// Draws until the plate or the picture is all there.
        fn tick(&self) {
            self.obj().queue_draw();
            if self.is_ticking.replace(true) {
                return;
            }
            self.obj().add_tick_callback(|view, _| {
                let imp = view.imp();
                let until = match imp.arrives.get() {
                    Some((from, takes)) => from + takes,
                    None if imp.texture.borrow().is_none() && imp.cover.borrow().is_some() => {
                        imp.missing.get() + PLATE_AFTER + ARRIVES
                    }
                    None => 0,
                };
                if now() >= until || !view.settings().is_gtk_enable_animations() {
                    imp.arrives.take();
                    imp.before.take();
                    // The plate still comes, all at once.
                    if now() >= until {
                        imp.is_ticking.set(false);
                        view.queue_draw();
                        return glib::ControlFlow::Break;
                    }
                }
                if imp.texture.borrow().is_some() || now() >= imp.missing.get() + PLATE_AFTER {
                    view.queue_draw();
                }
                glib::ControlFlow::Continue
            });
        }

        /// Nothing is there from now on.
        pub fn empty(&self) {
            self.texture.take();
            self.before.take();
            self.arrives.take();
            self.missing.set(now());
            if self.cover.borrow().is_some() && self.obj().is_mapped() {
                self.tick();
            }
        }

        pub fn stop(&self) {
            if let Some(loading) = self.loading.take() {
                loading.abort();
            }
        }

        pub fn load(&self) {
            let obj = self.obj();
            let cover = self.cover.borrow();
            let (Some(cover), Some(pictures)) = (&*cover, self.pictures.get()) else { return };
            if obj.width() == 0 || !obj.is_mapped() {
                return;
            }
            let size = pictures.size_of(self.picture.get());
            let asked = Some((cover.id.clone(), size));
            // A larger one than needed is good enough.
            if self.asked.borrow().as_ref().is_some_and(|(id, had)| *id == cover.id && *had >= size) {
                return;
            }
            self.asked.replace(asked);
            self.stop();
            if let Some(texture) = pictures.ready(cover, size) {
                return self.show(Some(texture));
            }
            // Until it is here, the same picture in another size. One cover follows another only when it is sharp.
            if let Some(other) = pictures.any(cover) {
                self.show(Some(other));
            } else if self.texture.borrow().is_none() {
                self.missing.set(now());
                self.tick();
            }
            let (this, cover, pictures) = (obj.downgrade(), cover.clone(), pictures.clone());
            let loading = glib::spawn_future_local(async move {
                let texture = pictures.load(&cover, size).await;
                let Some(this) = this.upgrade() else { return };
                if texture.is_none() {
                    // The next time it comes into view it is tried again.
                    this.imp().asked.take();
                }
                this.imp().show(texture.or_else(|| pictures.any(&cover)));
            });
            self.loading.replace(Some(loading));
        }

        fn show(&self, texture: Option<gdk::Texture>) {
            tracing::trace!(at = glib::real_time(), "cover");
            self.symbol.set_visible(texture.is_none());
            let id = self.cover.borrow().as_ref().map(|cover| cover.id.clone());
            let is_other = self.shown.replace(id.clone().filter(|_| texture.is_some())) != id;
            let soft = self.obj().is_mapped() && self.obj().settings().is_gtk_enable_animations();
            let before = self.texture.replace(texture);
            let waited = now() - self.missing.get();
            if self.texture.borrow().is_none() || !soft {
                self.arrives.take();
                self.before.take();
            } else if before.is_none() && waited > AT_ONCE {
                self.arrives.set(Some((self.missing.get() + (waited + STEP - 1) / STEP * STEP, ARRIVES)));
                return self.tick();
            } else if before.is_some() && is_other && self.follows.get() {
                self.before.replace(before);
                self.arrives.set(Some((now(), FOLLOWS)));
                return self.tick();
            }
            self.obj().queue_draw();
        }

        /// Only the large cover of a page and of Now Playing has corners like libadwaita's cards.
        pub fn radius(&self) -> f32 {
            match (self.obj().width(), self.picture.get()) {
                (200.., Picture::Page | Picture::NowPlaying) => 12.0,
                (LARGE.., _) => 8.0,
                (48.., _) => 6.0,
                _ => 4.0,
            }
        }
    }
}

/// Fills `area`, whatever the picture's shape is. `pixel` is how wide one pixel of the screen is.
pub fn draw_picture(snapshot: &gtk::Snapshot, texture: &gdk::Texture, area: &graphene::Rect, pixel: f32) {
    // GTK scales a texture to the size it is given, not to the pixels of the screen: at 200 % it would draw half of
    // what the picture has. So it gets the pixels.
    let (width, height) = (area.width() / pixel, area.height() / pixel);
    let (across, down) = (texture.width() as f32, texture.height() as f32);
    let scale = (width / across).max(height / down);
    let (across, down) = (across * scale, down * scale);
    let place = graphene::Rect::new((width - across) / 2.0, (height - down) / 2.0, across, down);
    let filter = if scale < 0.7 { gsk::ScalingFilter::Trilinear } else { gsk::ScalingFilter::Linear };
    snapshot.save();
    snapshot.translate(&graphene::Point::new(area.x(), area.y()));
    snapshot.scale(pixel, pixel);
    snapshot.append_scaled_texture(texture, filter, &place);
    snapshot.restore();
}

glib::wrapper! {
    pub struct CoverView(ObjectSubclass<imp::CoverView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl CoverView {
    pub fn new(pictures: &Rc<Pictures>, picture: Picture) -> Self {
        let view: Self = glib::Object::new();
        view.imp().picture.set(picture);
        let _ = view.imp().pictures.set(pictures.clone());
        view
    }

    /// A small one with a fixed size, for where the layout does not give one.
    pub fn sized(pictures: &Rc<Pictures>, side: i32) -> Self {
        let view = Self::new(pictures, Picture::Small);
        view.set_side(side);
        view.set_halign(gtk::Align::Center);
        view.set_valign(gtk::Align::Center);
        view
    }

    /// Before `show`.
    pub fn set_picture(&self, picture: Picture) {
        self.imp().picture.set(picture);
    }

    pub fn set_side(&self, side: i32) {
        self.imp().side.set(side);
        self.queue_resize();
    }

    /// Small pictures of artists are `round`, and a picture Segno made for a playlist stands as it is.
    pub fn set_shape(&self, thing: &Thing, round: bool) {
        self.imp().round.set(round && matches!(thing, Thing::Artist(_)));
        self.imp()
            .plain
            .set(matches!(thing, Thing::Playlist(_)) && thing.cover().is_some_and(|cover| cover.generated));
    }

    /// With a shadow.
    pub fn lifted(self) -> Self {
        self.lift();
        self
    }

    pub fn lift(&self) {
        self.imp().lifted.set(true);
    }

    /// The old picture stays until the new one is ready (REQ-BRW-11). `symbol` stands for a missing one.
    pub fn show(&self, cover: Option<&Cover>, symbol: &str) {
        let imp = self.imp();
        if *imp.cover.borrow() == cover.cloned() && (cover.is_some() || imp.texture.borrow().is_none()) {
            if cover.is_none() {
                imp.symbol.set_icon_name(Some(symbol));
                imp.symbol.set_visible(true);
            } else if imp.asked.borrow().is_some() {
                // It may be wanted larger now.
                imp.load();
            }
            return;
        }
        imp.symbol.set_icon_name(Some(symbol));
        imp.cover.replace(cover.cloned());
        if cover.is_some() {
            imp.symbol.set_visible(false);
            return imp.load();
        }
        imp.stop();
        imp.asked.take();
        imp.empty();
        imp.symbol.set_visible(true);
        self.queue_draw();
    }

    /// As `show`, for a place that is used for something else now: the old picture would be a wrong one.
    pub fn show_other(&self, cover: Option<&Cover>, symbol: &str) {
        let imp = self.imp();
        if *imp.cover.borrow() != cover.cloned() {
            imp.stop();
            imp.asked.take();
            imp.empty();
            self.queue_draw();
        }
        self.show(cover, symbol);
    }

    pub fn texture(&self) -> Option<gdk::Texture> {
        self.imp().texture.borrow().clone()
    }

    pub fn cover(&self) -> Option<Cover> {
        self.imp().cover.borrow().clone()
    }

    /// Another cover follows at this place softly.
    pub fn following(self) -> Self {
        self.imp().follows.set(true);
        self
    }

    /// While it is drawn elsewhere, on its way.
    pub fn set_away(&self, away: bool) {
        if self.imp().away.replace(away) != away {
            self.queue_draw();
        }
    }

    /// Its corners, and how much of a shadow and of an edge it has.
    pub fn look(&self) -> (f32, f32, f32) {
        let imp = self.imp();
        if imp.plain.get() {
            return (0.0, 0.0, 0.0);
        }
        let radius = if imp.round.get() { self.width() as f32 / 2.0 } else { imp.radius() };
        (radius, if imp.lifted.get() { 1.0 } else { 0.0 }, 1.0)
    }
}
