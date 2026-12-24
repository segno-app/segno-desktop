//! ▶ on a cover: in its corner in place of the mark, or on the whole of a small cover in a row (docs/design-guide.md,
//! section 4).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{glib, prelude::*, subclass::prelude::*};

use super::{
    marks::{self, LARGE, Marks},
    signs,
};
use crate::{theme::neutral, thing::Start};

const SIGN: &str = "media-playback-start-symbolic";
/// The pointer rests so long before ▶ appears.
pub const REST: Duration = Duration::from_millis(150);
/// A cover under this size has the small corners.
const TINY: i32 = 48;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Ring {
        /// How much was heard, from 0 to 1. Without it there is no ring.
        pub heard: Cell<Option<f64>>,
        /// On the large set, or on a cover in a row that is not tiny.
        pub is_large: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Ring {
        const NAME: &'static str = "SegnoRing";
        type Type = super::Ring;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Ring {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_can_target(false);
            self.obj().set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl WidgetImpl for Ring {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let Some(heard) = self.heard.get() else { return };
            let (width, height) = (self.obj().width() as f32, self.obj().height() as f32);
            let (across, line) = if self.is_large.get() { (30.0, 2.5) } else { (24.0, 2.0) };
            // The two parts must not rest on their colours alone then.
            let rest = if adw::StyleManager::default().is_high_contrast() { 1.0 } else { line };
            // Never empty and never closed.
            let part = heard.clamp(0.05, 0.95);
            let middle = (width / 2.0, height / 2.0);
            marks::ring(snapshot, part, middle, across, (line, rest), &neutral::PLAY_TRACK);
        }
    }
}

glib::wrapper! {
    /// Round ▶ when it resumes: how much of the album was heard.
    pub struct Ring(ObjectSubclass<imp::Ring>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Ring {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Ring {
    fn show(&self, heard: Option<f64>) {
        if self.imp().heard.replace(heard) != heard {
            self.queue_draw();
        }
    }

    fn set_large(&self, is_large: bool) {
        if self.imp().is_large.replace(is_large) != is_large {
            self.queue_draw();
        }
    }
}

/// The round button in the corner.
pub struct Corner {
    pub button: gtk::Button,
    sign: gtk::Image,
    ring: Ring,
    marks: Marks,
    resting: RefCell<Option<glib::SourceId>>,
}

impl Corner {
    pub fn new(over: &gtk::Overlay, marks: &Marks, play: impl Fn() + 'static) -> Rc<Self> {
        let sign = gtk::Image::from_icon_name(SIGN);
        let ring = Ring::default();
        let inside = gtk::Overlay::builder().child(&sign).build();
        inside.add_overlay(&ring);
        let button = gtk::Button::builder().child(&inside).css_classes(["over-cover", "circular"]).build();
        // What the keyboard reaches is the tile or row. Play is in its menu.
        button.set_focusable(false);
        button.set_halign(gtk::Align::Start);
        button.set_valign(gtk::Align::End);
        button.set_can_target(false);
        button.connect_clicked(move |_| play());
        over.add_overlay(&button);
        let (marks, resting) = (marks.clone(), RefCell::default());
        let corner = Rc::new(Self { button, sign, ring, marks, resting });
        let motion = gtk::EventControllerMotion::new();
        let entered = corner.clone();
        motion.connect_enter(move |_, _, _| entered.enter());
        let left = corner.clone();
        motion.connect_leave(move |_| left.leave());
        over.add_controller(motion);
        corner
    }

    pub fn say(&self, start: Start) {
        self.ring.show(start.heard());
        let words = start.words();
        self.button.set_tooltip_text(Some(&words));
        self.button.update_property(&[gtk::accessible::Property::Label(&words)]);
    }

    fn enter(self: &Rc<Self>) {
        let corner = Rc::downgrade(self);
        let show = move || _ = corner.upgrade().map(|corner| corner.show());
        if let Some(before) = self.resting.replace(Some(glib::timeout_add_local_once(REST, show))) {
            before.remove();
        }
    }

    fn show(&self) {
        self.resting.take();
        let is_large = self.marks.width() >= LARGE;
        let high = if is_large { 14.0 } else { 11.0 };
        if is_large {
            self.button.add_css_class("large")
        } else {
            self.button.remove_css_class("large")
        }
        // The edge is half as wide where the screen has the pixels for it.
        if self.button.scale_factor() > 1 {
            self.button.add_css_class("fine")
        } else {
            self.button.remove_css_class("fine")
        }
        self.ring.set_large(is_large);
        self.sign.set_pixel_size(signs::side_for(&self.button, SIGN, high));
        self.button.add_css_class("shown");
        self.button.set_can_target(true);
        self.marks.cover(true);
    }

    fn leave(&self) {
        if let Some(resting) = self.resting.take() {
            resting.remove();
        }
        self.button.remove_css_class("shown");
        self.button.set_can_target(false);
        self.marks.cover(false);
    }
}

/// On a cover under 64 in a row. The style shows it while the pointer is on the row. A `GtkButton` would let the
/// second press of a double click through to the row, which would play it once more.
pub struct RowPlay {
    pub sign: gtk::Image,
    ring: Ring,
    side: Rc<Cell<i32>>,
}

impl RowPlay {
    pub fn new(over: &gtk::Overlay, play: impl Fn() + 'static) -> Self {
        let sign = gtk::Image::from_icon_name(SIGN);
        sign.add_css_class("row-play");
        sign.set_accessible_role(gtk::AccessibleRole::Presentation);
        let side = Rc::new(Cell::new(TINY));
        let fitted = side.clone();
        sign.connect_map(move |sign| fit(sign, fitted.get()));
        let click = gtk::GestureClick::new();
        click.connect_pressed(|click, presses, _, _| {
            if presses > 1 {
                click.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        click.connect_released(move |click, presses, _, _| {
            click.set_state(gtk::EventSequenceState::Claimed);
            if presses == 1 {
                play();
            }
        });
        sign.add_controller(click);
        over.add_overlay(&sign);
        let ring = Ring::default();
        ring.add_css_class("row-ring");
        sign.bind_property("visible", &ring, "visible").build();
        over.add_overlay(&ring);
        Self { sign, ring, side }
    }

    pub fn set_side(&self, side: i32) {
        if self.side.replace(side) != side && self.sign.is_mapped() {
            fit(&self.sign, side);
        }
        self.ring.set_large(side >= TINY);
    }

    pub fn say(&self, start: Start) {
        self.ring.show(start.heard());
        self.sign.set_tooltip_text(Some(&start.words()));
    }
}

fn fit(sign: &gtk::Image, side: i32) {
    if side < TINY {
        sign.add_css_class("tiny")
    } else {
        sign.remove_css_class("tiny")
    }
    let high = (side as f32 * 0.28).round().max(11.0);
    sign.set_pixel_size(signs::side_for(sign, SIGN, high));
}
