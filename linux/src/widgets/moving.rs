//! Leads from what is on the screen to what comes next (REQ-MOV-01). The new page is there and usable at once. Over it
//! the picture of the old one fades out, and a cover that both show travels between its two places. Whatever is under
//! way can be interrupted: the next change begins with what is seen then. No stock widget carries something over.

use std::{
    cell::{Cell, RefCell},
    time::Duration,
};

use adw::prelude::*;
use gtk::{gdk, glib, graphene, gsk, subclass::prelude::*};

use super::{
    cover::{CoverView, draw_picture},
    marks::{self, Marks},
};
use crate::{names, theme::neutral};

/// So long the old page stays when the new one has nothing to show yet.
const HOLD: Duration = Duration::from_millis(100);
/// So far into a movement the covers of a page may still change places.
const SETTLED: f32 = 0.2;
/// The column beside a page is there long before.
const HELD_FOR: Duration = Duration::from_millis(900);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Another page.
    Page,
    /// The old words go before the new ones come, so that they never lie on each other.
    Words,
    /// Another list at the same place.
    List,
    /// The same page at another width: its covers glide to their new places.
    Width,
}

/// A cover that travels, at first with its marks, and finds the place where it lands once that is laid out.
pub struct Travel {
    pub from: CoverView,
    pub to: Box<dyn Fn() -> Option<CoverView>>,
}

/// Where a cover is and what it looks like there.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    x: f32,
    y: f32,
    side: f32,
    radius: f32,
    shadow: f32,
    /// 0 for a picture that stands as it is.
    edge: f32,
}

impl Place {
    fn towards(self, to: Self, part: f32) -> Self {
        let mix = |from: f32, to: f32| from + (to - from) * part;
        Self {
            x: mix(self.x, to.x),
            y: mix(self.y, to.y),
            side: mix(self.side, to.side),
            radius: mix(self.radius, to.radius),
            shadow: mix(self.shadow, to.shadow),
            edge: mix(self.edge, to.edge),
        }
    }
}

mod imp {
    use super::*;

    pub struct Traveller {
        pub from: Place,
        pub texture: Option<gdk::Texture>,
        pub cover: Option<segno_client::api::Cover>,
        pub marks: Option<(gsk::RenderNode, f32)>,
        pub to: Box<dyn Fn() -> Option<CoverView>>,
        pub target: RefCell<Option<CoverView>>,
        pub at: Cell<Place>,
    }

    /// A cover of a page that gets another width.
    pub struct Glider {
        pub from: Place,
        pub texture: gdk::Texture,
        pub id: String,
        /// Where it is afterwards, once that is laid out. Without a place it fades with the old page.
        pub to: Option<CoverView>,
        /// What is drawn on it, and at which size.
        pub marks: Option<(gsk::RenderNode, f32)>,
    }

    pub struct Run {
        pub kind: Kind,
        pub gliders: RefCell<Vec<Glider>>,
        /// What was seen when it began, without the cover that travels.
        pub before: Option<gsk::RenderNode>,
        pub traveller: Option<Traveller>,
        /// Until then nothing of what it leads to was seen, or even laid out.
        pub is_drawn: Cell<bool>,
        pub animation: adw::Animation,
        /// The buttons of the window, which are at one place on both sides.
        pub steady: Option<graphene::Rect>,
    }

    #[derive(Default)]
    pub struct Moving {
        pub run: RefCell<Option<Run>>,
        pub part: Cell<f64>,
        /// Tells a late start of an earlier change.
        pub count: Cell<u32>,
        /// Its picture is taken, without the cover that is on its way.
        pub is_pictured: Cell<bool>,
        /// The width the child has already while this one still gets there.
        pub held: Cell<Option<i32>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Moving {
        const NAME: &'static str = "SegnoMoving";
        type Type = super::Moving;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Moving {
        fn dispose(&self) {
            self.obj().finish();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Moving {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            self.obj().first_child().map_or(gtk::SizeRequestMode::ConstantSize, |child| child.request_mode())
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            self.obj().first_child().map_or((0, 0, -1, -1), |child| child.measure(orientation, for_size))
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let Some(child) = self.obj().first_child() else { return };
            if self.held.get() == Some(width) {
                self.held.take();
                self.obj().set_overflow(gtk::Overflow::Visible);
            }
            let held = self.held.get().unwrap_or(width);
            let least = child.measure(gtk::Orientation::Horizontal, -1).0;
            child.allocate(held.max(least), height, baseline, None);
        }

        fn unmap(&self) {
            self.obj().finish();
            self.parent_unmap();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let run = self.run.borrow();
            let Some(run) = &*run else { return self.parent_snapshot(snapshot) };
            run.is_drawn.set(true);
            let part = self.part.get() as f32;
            let travels = run.traveller.as_ref().is_some_and(|traveller| self.locate(traveller, part));
            match (run.kind, travels) {
                (_, true) => {
                    let (old, new) =
                        ((1.0 - part / 0.5).clamp(0.0, 1.0), ((part - 0.45) / 0.5).clamp(0.0, 1.0));
                    match &run.steady {
                        Some(steady) => self.around(snapshot, steady, run, part, old, new),
                        None => self.one_after_the_other(snapshot, run, old, new),
                    }
                }
                (Kind::Words, _) => {
                    let (old, new) =
                        ((1.0 - part / 0.5).clamp(0.0, 1.0), ((part - 0.4) / 0.6).clamp(0.0, 1.0));
                    self.one_after_the_other(snapshot, run, old, new);
                }
                (Kind::Width, _) => {
                    // Lists fill their rows anew a moment after they get another width.
                    if part < SETTLED && !self.is_pictured.get() {
                        self.obj().match_gliders(run);
                    }
                    self.together(snapshot, run, part.clamp(0.0, 1.0));
                    let gliders = run.gliders.borrow();
                    gliders.iter().filter(|_| !self.is_pictured.get()).for_each(|glider| {
                        let to = glider.to.as_ref().and_then(|cover| self.obj().place_of(cover));
                        let left = if to.is_some() { 1.0 } else { (1.0 - part).clamp(0.0, 1.0) };
                        let at = to.map_or(glider.from, |to| glider.from.towards(to, part));
                        snapshot.push_opacity(f64::from(left));
                        let texture = glider.to.as_ref().and_then(CoverView::texture);
                        draw_cover(
                            snapshot,
                            at,
                            texture.as_ref().or(Some(&glider.texture)),
                            marks::edge(&*self.obj()),
                        );
                        draw_marks(snapshot, at, glider.marks.as_ref());
                        snapshot.pop();
                    });
                }
                _ => self.together(snapshot, run, part),
            }
            if let Some(traveller) = run.traveller.as_ref().filter(|_| travels && !self.is_pictured.get()) {
                draw(snapshot, traveller, part, marks::edge(&*self.obj()));
            }
        }
    }

    impl Moving {
        fn together(&self, snapshot: &gtk::Snapshot, run: &Run, part: f32) {
            snapshot.push_cross_fade(f64::from(part));
            run.before.as_ref().inspect(|before| snapshot.append_node(before));
            snapshot.pop();
            self.parent_snapshot(snapshot);
            snapshot.pop();
        }

        fn one_after_the_other(&self, snapshot: &gtk::Snapshot, run: &Run, old: f32, new: f32) {
            if let Some(before) = run.before.as_ref().filter(|_| old > 0.0) {
                snapshot.push_opacity(f64::from(old));
                snapshot.append_node(before);
                snapshot.pop();
            }
            if new > 0.0 {
                snapshot.push_opacity(f64::from(new));
                self.parent_snapshot(snapshot);
                snapshot.pop();
            }
        }

        /// One after the other everywhere but at `steady`, where nothing changes and so nothing may vanish.
        fn around(
            &self,
            snapshot: &gtk::Snapshot,
            steady: &graphene::Rect,
            run: &Run,
            part: f32,
            old: f32,
            new: f32,
        ) {
            let (width, height) = (self.obj().width() as f32, self.obj().height() as f32);
            let (left, right) = (steady.x(), steady.x() + steady.width());
            let bottom = steady.y() + steady.height();
            snapshot.push_clip(steady);
            self.together(snapshot, run, part);
            snapshot.pop();
            for area in [
                graphene::Rect::new(0.0, bottom, width, height - bottom),
                graphene::Rect::new(0.0, 0.0, left, bottom),
                graphene::Rect::new(right, 0.0, width - right, bottom),
                graphene::Rect::new(left, 0.0, right - left, steady.y()),
            ] {
                if area.width() > 0.0 && area.height() > 0.0 {
                    snapshot.push_clip(&area);
                    self.one_after_the_other(snapshot, run, old, new);
                    snapshot.pop();
                }
            }
        }

        /// Where the cover is now. `false` when there is no place for it to land.
        fn locate(&self, traveller: &Traveller, part: f32) -> bool {
            let mut target = traveller.target.borrow_mut();
            if target.is_none() {
                let found =
                    (traveller.to)().filter(|cover| cover.is_mapped() && cover.cover() == traveller.cover);
                *target = found.filter(|cover| self.obj().sees(cover)).inspect(|cover| cover.set_away(true));
            }
            let place = target.as_ref().and_then(|cover| self.obj().place_of(cover));
            place.inspect(|place| traveller.at.set(traveller.from.towards(*place, part))).is_some()
        }
    }

    fn draw(snapshot: &gtk::Snapshot, traveller: &Traveller, part: f32, edge: f32) {
        let at = traveller.at.get();
        // The larger one as soon as it is there, at once: a fade from blurry to sharp would be seen.
        let landing = traveller.target.borrow().as_ref().and_then(CoverView::texture);
        let texture = landing.iter().chain(&traveller.texture).max_by_key(|texture| texture.width());
        draw_cover(snapshot, at, texture, edge);
        let left = (1.0 - part / 0.5).clamp(0.0, 1.0);
        if left > 0.0 {
            snapshot.push_opacity(f64::from(left));
            draw_marks(snapshot, at, traveller.marks.as_ref());
            snapshot.pop();
        }
    }

    fn draw_marks(snapshot: &gtk::Snapshot, at: Place, marks: Option<&(gsk::RenderNode, f32)>) {
        let Some((marks, side)) = marks else { return };
        snapshot.save();
        snapshot.translate(&graphene::Point::new(at.x, at.y));
        snapshot.scale(at.side / side, at.side / side);
        snapshot.append_node(marks);
        snapshot.restore();
    }

    fn draw_cover(snapshot: &gtk::Snapshot, at: Place, texture: Option<&gdk::Texture>, pixel: f32) {
        let area = graphene::Rect::new(at.x, at.y, at.side, at.side);
        let outline = gsk::RoundedRect::from_rect(area, at.radius);
        if at.shadow > 0.0 {
            let mut shade = neutral::SHADOW;
            shade.set_alpha(shade.alpha() * at.shadow);
            snapshot.append_outset_shadow(&outline, &shade, 0.0, 6.0, 0.0, 22.0);
        }
        snapshot.push_rounded_clip(&outline);
        match texture {
            Some(texture) => draw_picture(snapshot, texture, &area, pixel),
            None => snapshot.append_color(&neutral::PLATE, &area),
        }
        snapshot.pop();
        if at.edge > 0.0 {
            let mut line = neutral::HAIRLINE;
            line.set_alpha(line.alpha() * at.edge);
            snapshot.append_border(&outline, &[pixel; 4], &[line; 4]);
        }
    }
}

glib::wrapper! {
    pub struct Moving(ObjectSubclass<imp::Moving>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Moving {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let moving: Self = glib::Object::new();
        moving.set_content(child);
        moving
    }

    pub fn set_content(&self, child: &impl IsA<gtk::Widget>) {
        child.set_parent(self);
    }

    /// Carries out `change` at once and leads over to it. `is_ready`: whether there is something to see already.
    pub fn change(
        &self,
        kind: Kind,
        travel: Option<Travel>,
        is_ready: impl Fn() -> bool + 'static,
        change: impl FnOnce(),
    ) {
        if !self.is_mapped() || self.width() == 0 || !self.settings().is_gtk_enable_animations() {
            self.finish();
            return change();
        }
        let imp = self.imp();
        let count = imp.count.get() + 1;
        imp.count.set(count);
        let left = travel.as_ref().map(|travel| travel.from.clone());
        let traveller = travel.and_then(|travel| self.depart(travel));
        let steady = traveller.is_some().then(|| window_buttons(self.upcast_ref())).flatten();
        let steady = steady.and_then(|buttons| buttons.compute_bounds(self));
        let gliders = if kind == Kind::Width { self.gliders() } else { Vec::new() };
        let before = self.picture();
        gliders.iter().filter_map(|glider| glider.to.as_ref()).for_each(|cover| lift(cover, false));
        left.inspect(|cover| lift(cover, false));
        self.finish();
        change();
        // What the change led to may have begun another one.
        if imp.count.get() != count {
            return;
        }

        let weak = self.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |part| {
            let Some(moving) = weak.upgrade() else { return };
            moving.imp().part.set(part);
            moving.queue_draw();
        });
        // For a look at single moments.
        let slow = names::test_setting("SEGNO_APP_SLOW").and_then(|times| times.parse().ok()).unwrap_or(1.0);
        let spring = match kind {
            // As libadwaita moves the column beside it.
            Kind::Width => Some(adw::SpringParams::new(1.0, 0.5, 500.0 / (slow * slow))),
            _ => traveller.is_some().then(|| adw::SpringParams::new(1.0, 1.0, 900.0 / (slow * slow))),
        };
        let animation: adw::Animation = if let Some(spring) = spring {
            adw::SpringAnimation::new(self, 0.0, 1.0, spring, target).upcast()
        } else {
            adw::TimedAnimation::builder()
                .widget(self)
                .value_from(0.0)
                .value_to(1.0)
                .duration((if kind == Kind::Page { 220.0 } else { 200.0 } * slow) as u32)
                // Out alone is mostly over after two or three frames, so that a page seems to be there at once.
                .easing(if kind == Kind::Page {
                    adw::Easing::EaseInOutQuad
                } else {
                    adw::Easing::EaseOutCubic
                })
                .target(&target)
                .build()
                .upcast()
        };
        let weak = self.downgrade();
        animation.connect_done(move |_| {
            _ = weak
                .upgrade()
                .filter(|moving| moving.imp().count.get() == count)
                .map(|moving| moving.finish());
        });
        imp.part.set(0.0);
        imp.run.replace(Some(imp::Run {
            kind,
            gliders: RefCell::new(gliders),
            before,
            traveller,
            is_drawn: Cell::default(),
            animation: animation.clone(),
            steady,
        }));
        self.queue_draw();
        // Another page has another colour, and the frame that brings it takes long. It comes before the movement.
        if kind != Kind::Page && is_ready() {
            return animation.play();
        }
        let (weak, began) = (self.downgrade(), Cell::new(None));
        self.add_tick_callback(move |_, clock| {
            let moving = weak.upgrade().filter(|moving| moving.imp().count.get() == count);
            if moving.is_none_or(|moving| moving.imp().run.borrow().is_none()) {
                return glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let Some(since) = began.get() else {
                began.set(Some(now));
                return glib::ControlFlow::Continue;
            };
            if is_ready() || now - since >= HOLD.as_micros() as i64 {
                animation.play();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// The page is laid out for `width` at once, while the column beside it still moves.
    pub fn widen(&self, width: i32) {
        if !self.is_mapped() || !self.settings().is_gtk_enable_animations() {
            return;
        }
        self.change(
            Kind::Width,
            None,
            || true,
            || {
                self.set_overflow(gtk::Overflow::Hidden);
                self.imp().held.set(Some(width));
                self.queue_resize();
            },
        );
        // Should it never get exactly so wide.
        let weak = self.downgrade();
        let count = self.imp().count.get();
        glib::timeout_add_local_once(HELD_FOR, move || {
            let moving = weak.upgrade().filter(|moving| moving.imp().count.get() == count);
            if let Some(moving) = moving.filter(|moving| moving.imp().held.take().is_some()) {
                moving.set_overflow(gtk::Overflow::Visible);
                moving.queue_allocate();
            }
        });
    }

    /// The covers in sight, which the picture of the page leaves out from now on.
    fn gliders(&self) -> Vec<imp::Glider> {
        let covers = covers(self.upcast_ref()).into_iter().filter(|cover| self.sees(cover));
        let gliders = covers.filter_map(|cover| {
            let glider = imp::Glider {
                from: self.place_of(&cover)?,
                texture: cover.texture()?,
                id: cover.cover()?.id,
                to: Some(cover.clone()),
                marks: marks_on(&cover),
            };
            lift(&cover, true);
            Some(glider)
        });
        gliders.collect()
    }

    /// Lists use their rows for other albums at another width, so the covers are found again by what they show.
    fn match_gliders(&self, run: &imp::Run) {
        let mut gliders = run.gliders.borrow_mut();
        let landed: Vec<_> = gliders.iter_mut().map(|glider| glider.to.take()).collect();
        landed.iter().flatten().for_each(|cover| lift(cover, false));
        let mut here: Vec<_> = covers(self.upcast_ref())
            .into_iter()
            .filter(|cover| self.sees(cover))
            .filter_map(|cover| Some((cover.cover()?.id, cover)))
            .collect();
        for (glider, old) in gliders.iter_mut().zip(landed) {
            let same = |(id, _): &(String, CoverView)| *id == glider.id;
            // The same widget first: an album may be in several shelves.
            let place = here
                .iter()
                .position(|found| same(found) && Some(&found.1) == old.as_ref())
                .or_else(|| here.iter().position(same));
            glider.to = place.map(|place| here.remove(place).1);
            if let Some(cover) = &glider.to {
                glider.marks = marks_on(cover);
                lift(cover, true);
            }
        }
    }

    /// From where the cover is seen now, which may be on its way.
    fn depart(&self, travel: Travel) -> Option<imp::Traveller> {
        let cover = travel.from.cover();
        cover.as_ref()?;
        let under_way = {
            let run = self.imp().run.borrow();
            let same =
                run.as_ref().and_then(|run| run.traveller.as_ref()).filter(|before| before.cover == cover);
            same.filter(|before| before.target.borrow().is_some()).map(|before| before.at.get())
        };
        let from = match under_way {
            Some(place) => place,
            None => self.place_of(&travel.from).filter(|_| self.sees(&travel.from))?,
        };
        let marks = marks_on(&travel.from).filter(|_| under_way.is_none());
        lift(&travel.from, true);
        Some(imp::Traveller {
            from,
            texture: travel.from.texture(),
            cover,
            marks,
            to: travel.to,
            target: RefCell::default(),
            at: Cell::new(from),
        })
    }

    /// As it is seen now, without a cover on its way. `GtkWidgetPaintable` has only what was drawn last.
    fn picture(&self) -> Option<gsk::RenderNode> {
        if let Some(run) = self.imp().run.borrow().as_ref().filter(|run| !run.is_drawn.get()) {
            return run.before.clone();
        }
        let snapshot = gtk::Snapshot::new();
        self.imp().is_pictured.set(true);
        self.imp().snapshot(&snapshot);
        self.imp().is_pictured.set(false);
        snapshot.to_node()
    }

    fn place_of(&self, cover: &CoverView) -> Option<Place> {
        let area = cover.compute_bounds(self)?;
        let (radius, shadow, edge) = cover.look();
        Some(Place { x: area.x(), y: area.y(), side: area.width(), radius, shadow, edge })
    }

    /// Whether at least its middle is in sight.
    fn sees(&self, cover: &CoverView) -> bool {
        let Some(area) = cover.compute_bounds(self) else { return false };
        let middle = area.center();
        // What scrolls it may show less than the whole.
        let scroller = cover.ancestor(gtk::ScrolledWindow::static_type());
        let sight = scroller.and_then(|scroller| scroller.compute_bounds(self));
        area.width() > 0.0
            && (0.0..self.height() as f32).contains(&middle.y())
            && sight.is_none_or(|sight| sight.contains_point(&middle))
    }

    /// Everything is where it belongs.
    fn finish(&self) {
        let Some(run) = self.imp().run.take() else { return };
        run.animation.pause();
        for cover in run.gliders.take().into_iter().filter_map(|glider| glider.to) {
            lift(&cover, false);
        }
        if let Some(cover) = run.traveller.and_then(|traveller| traveller.target.take()) {
            cover.set_away(false);
        }
        self.queue_draw();
    }
}

/// The label inside `line` says something else from now on.
pub fn change_words(line: &Moving, label: &gtk::Label, words: &str) {
    if label.label() != words {
        line.change(Kind::Words, None, || true, || label.set_label(words));
    }
}

fn picture_of(widget: &gtk::Widget) -> Option<gsk::RenderNode> {
    let snapshot = gtk::Snapshot::new();
    widget.parent()?.snapshot_child(widget, &snapshot);
    snapshot.to_node()
}

/// The badge and the ring that a tile has on its cover.
fn marks_of(cover: &CoverView) -> Option<Marks> {
    let siblings = std::iter::successors(cover.next_sibling(), gtk::Widget::next_sibling);
    siblings.filter_map(|widget| widget.downcast().ok()).next()
}

fn marks_on(cover: &CoverView) -> Option<(gsk::RenderNode, f32)> {
    let marks = marks_of(cover).filter(WidgetExt::is_mapped)?;
    Some((picture_of(marks.upcast_ref())?, cover.width() as f32))
}

/// Takes a cover with its marks away from its place, or puts it back.
fn lift(cover: &CoverView, away: bool) {
    cover.set_away(away);
    marks_of(cover).inspect(|marks| marks.set_opacity(if away { 0.0 } else { 1.0 }));
}

fn covers(widget: &gtk::Widget) -> Vec<CoverView> {
    let mut found = Vec::new();
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if widget.is_mapped() {
            match widget.downcast_ref::<CoverView>() {
                Some(cover) => found.push(cover.clone()),
                None => found.extend(covers(&widget)),
            }
        }
        child = widget.next_sibling();
    }
    found
}

fn window_buttons(widget: &gtk::Widget) -> Option<gtk::Widget> {
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if widget.is_mapped() {
            if widget.is::<gtk::WindowControls>() && widget.width() > 0 {
                return Some(widget);
            }
            if let Some(found) = window_buttons(&widget) {
                return Some(found);
            }
        }
        child = widget.next_sibling();
    }
    None
}
