//! What stands on a cover: its stars, and whether it plays or how much of it was heard. Drawn, because the sizes follow
//! the cover's, and because a page has hundreds of them.

use std::cell::{Cell, RefCell};

use gtk::{gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};

use super::signs;

use crate::{playing::Playing, theme::neutral};

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Playing(Playing),
    /// How much was heard, from 0 to 1.
    Unfinished(f64),
}

impl Mark {
    pub fn words(&self) -> String {
        match self {
            Self::Playing(playing) => playing.words(),
            Self::Unfinished(part) => format!("Unfinished, {:.0} %", part * 100.0),
        }
    }
}

/// Smaller covers have no marks.
pub const SMALLEST: i32 = 64;
/// From this width on a cover has the large set, and larger corners.
pub const LARGE: i32 = 120;

/// The two sets of marks.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Step {
    side: f32,
    letters: f32,
    inset: f32,
    radius: f32,
    /// The ring in its disc.
    ring: f32,
}

/// The line of the ring.
const LINE: f32 = 2.5;

fn step(cover: i32) -> Option<Step> {
    match cover {
        ..SMALLEST => None,
        SMALLEST..LARGE => Some(Step { side: 16.0, letters: 10.0, inset: 5.0, radius: 4.5, ring: 12.0 }),
        _ => Some(Step { side: 20.0, letters: 12.0, inset: 7.0, radius: 5.6, ring: 14.0 }),
    }
}

/// How wide and high a sign is drawn at most. The speaker without waves is as large as the same speaker with them.
fn room(name: &str, is_large: bool) -> (f32, f32) {
    match (name, is_large) {
        ("audio-volume-high-symbolic", false) => (10.0, 8.5),
        ("audio-volume-high-symbolic", true) => (12.0, 10.0),
        ("segno-speaker-quiet-symbolic", false) => (10.0, 8.5),
        ("segno-speaker-quiet-symbolic", true) => (12.0, 10.0),
        ("phone-symbolic", false) => (7.0, 9.5),
        ("phone-symbolic", true) => (8.0, 12.0),
        ("segno-laptop-symbolic", false) => (11.0, 8.0),
        ("segno-laptop-symbolic", true) => (13.0, 10.0),
        (_, false) => (11.0, 9.5),
        (_, true) => (13.0, 12.0),
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Marks {
        pub stars: Cell<u8>,
        pub mark: RefCell<Option<Mark>>,
        /// ▶ is at the place of the mark.
        pub covered: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Marks {
        const NAME: &'static str = "SegnoMarks";
        type Type = super::Marks;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Marks {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_can_target(false);
            self.obj().set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl WidgetImpl for Marks {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (width, height) = (self.obj().width(), self.obj().height() as f32);
            let Some(step) = step(width) else { return };
            if self.stars.get() > 0 {
                let place = (width as f32 - step.inset - step.side, step.inset);
                self.stars(snapshot, step, place);
            }
            match self.mark.borrow().as_ref().filter(|_| !self.covered.get()) {
                Some(Mark::Unfinished(part)) => {
                    let place = (step.inset, height - step.inset - step.side);
                    self.disc(snapshot, square(place, step.side), step.side / 2.0);
                    let middle = (place.0 + step.side / 2.0, place.1 + step.side / 2.0);
                    ring(snapshot, *part, middle, step.ring, (LINE, LINE), &neutral::TRACK);
                }
                Some(Mark::Playing(playing)) => {
                    let place = (step.inset, height - step.inset - step.side);
                    self.disc(snapshot, square(place, step.side), step.side / 2.0);
                    self.sign(snapshot, playing.icon(), place, step);
                }
                None => {}
            }
        }
    }

    impl Marks {
        fn stars(&self, snapshot: &gtk::Snapshot, step: Step, place: (f32, f32)) {
            self.disc(snapshot, square(place, step.side), step.radius);
            let text = self.obj().create_pango_layout(Some(&self.stars.get().to_string()));
            let mut font = pango::FontDescription::new();
            font.set_absolute_size(f64::from(step.letters) * f64::from(pango::SCALE));
            font.set_weight(pango::Weight::Semibold);
            text.set_font_description(Some(&font));
            let (wide, high) = text.pixel_size();
            let middle = |side: i32| (step.side - side as f32) / 2.0;
            snapshot.save();
            snapshot.translate(&graphene::Point::new(place.0 + middle(wide), place.1 + middle(high)));
            snapshot.append_layout(&text, &neutral::VALUE);
            snapshot.restore();
        }

        fn sign(&self, snapshot: &gtk::Snapshot, name: &str, place: (f32, f32), step: Step) {
            let widget = self.obj();
            let drawn = signs::drawn(&*widget, name);
            let (wide, high) = room(name, widget.width() >= LARGE);
            let side = (wide / drawn.width()).min(high / drawn.height());
            // The middle of what is drawn stands in the middle of the disc.
            let middle = drawn.center();
            let at = |place: f32, middle: f32| place + step.side / 2.0 - middle * side;
            snapshot.save();
            snapshot.translate(&graphene::Point::new(at(place.0, middle.x()), at(place.1, middle.y())));
            let icon = signs::icon(&*widget, name, side.ceil() as i32);
            icon.snapshot_symbolic(snapshot, side.into(), side.into(), &[neutral::VALUE; 4]);
            snapshot.restore();
        }

        /// The dark ground of every mark.
        fn disc(&self, snapshot: &gtk::Snapshot, area: graphene::Rect, radius: f32) {
            let outline = gsk::RoundedRect::from_rect(area, radius);
            snapshot.push_rounded_clip(&outline);
            snapshot.append_color(&neutral::GROUND, &area);
            snapshot.pop();
            snapshot.append_border(&outline, &[edge(&*self.obj()); 4], &[neutral::EDGE; 4]);
        }
    }

    fn square(place: (f32, f32), side: f32) -> graphene::Rect {
        graphene::Rect::new(place.0, place.1, side, side)
    }
}

/// How wide the edge of a cover and of what stands on it is: one pixel of the screen.
pub fn edge(widget: &impl IsA<gtk::Widget>) -> f32 {
    let surface = widget.native().and_then(|native| native.surface());
    surface.map_or(1.0, |surface| 1.0 / surface.scale() as f32)
}

/// How much was heard, from the top and clockwise. `lines` are those of the heard part and of the rest, `across` is
/// how wide the ring is.
pub fn ring(
    snapshot: &gtk::Snapshot,
    part: f64,
    middle: (f32, f32),
    across: f32,
    lines: (f32, f32),
    track: &gdk::RGBA,
) {
    let radius = (across - lines.0) / 2.0;
    let all = gsk::PathBuilder::new();
    all.add_circle(&graphene::Point::new(middle.0, middle.1), radius);
    snapshot.append_stroke(&all.to_path(), &gsk::Stroke::new(lines.1), track);
    if part >= 1.0 {
        return;
    }
    let turn = part as f32 * std::f32::consts::TAU;
    let heard = gsk::PathBuilder::new();
    heard.move_to(middle.0, middle.1 - radius);
    let (x, y) = (middle.0 + radius * turn.sin(), middle.1 - radius * turn.cos());
    heard.svg_arc_to(radius, radius, 0.0, part > 0.5, true, x, y);
    snapshot.append_stroke(&heard.to_path(), &gsk::Stroke::new(lines.0), &neutral::VALUE);
}

glib::wrapper! {
    pub struct Marks(ObjectSubclass<imp::Marks>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Marks {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Marks {
    pub fn show(&self, stars: u8, mark: Option<Mark>) {
        let imp = self.imp();
        let same = imp.stars.replace(stars) == stars && *imp.mark.borrow() == mark;
        if !same {
            imp.mark.replace(mark);
            self.queue_draw();
        }
    }

    pub fn cover(&self, covered: bool) {
        if self.imp().covered.replace(covered) != covered {
            self.queue_draw();
        }
    }

    /// What the mark at this place says.
    pub fn words_at(&self, x: f64, y: f64) -> Option<String> {
        let imp = self.imp();
        let mark = imp.mark.borrow();
        let mark = mark.as_ref().filter(|_| !imp.covered.get())?;
        let step = step(self.width())?;
        let end = f64::from(step.side + step.inset);
        (x < end && y > f64::from(self.height()) - end).then(|| mark.words())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_grow_with_the_cover() {
        let side = |cover| step(cover).map(|step| step.side);
        assert_eq!([side(63), side(64), side(119)], [None, Some(16.0), Some(16.0)]);
        assert_eq!([side(120), side(236)], [Some(20.0), Some(20.0)]);
    }

    #[test]
    fn a_mark_says_how_much_was_heard() {
        assert_eq!(Mark::Unfinished(0.404).words(), "Unfinished, 40 %");
    }
}
