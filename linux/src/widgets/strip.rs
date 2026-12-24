//! The albums of an earlier queue as a row of small covers, as on the Mac: played ones dimmed, a ring around the one it
//! goes on in and a bar under it, fading out where more follow. No stock widget fades at its ends.

use std::{cell::Cell, rc::Rc};

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
use segno_client::library::EarlierQueue;

use super::cover::CoverView;
use crate::{pictures::Pictures, theme::neutral};

const WIDTH: i32 = 190;
const COVER: i32 = 30;
const STEP: i32 = COVER + 4;
/// How far the ring stands around its cover.
const RING: f32 = 1.5;
/// How far the bar ends below its cover.
const BAR: f32 = 6.0;
const PLAYED: f64 = 0.38;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Strip {
        /// The cover the queue goes on in, whether it has a ring, and how much of it was played.
        pub resume: Cell<Option<(usize, bool, f32)>>,
        pub fades_in: Cell<bool>,
        pub fades_out: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Strip {
        const NAME: &'static str = "SegnoStrip";
        type Type = super::Strip;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Strip {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Strip {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let size = if orientation == gtk::Orientation::Horizontal { WIDTH } else { COVER };
            (size, size, -1, -1)
        }

        fn size_allocate(&self, _width: i32, _height: i32, _baseline: i32) {
            let covers = std::iter::successors(self.obj().first_child(), gtk::Widget::next_sibling);
            for (cover, x) in covers.zip((0..).step_by(STEP as usize)) {
                cover.measure(gtk::Orientation::Horizontal, -1);
                cover.size_allocate(&gdk::Rectangle::new(x, 0, COVER, COVER), -1);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (width, side) = (WIDTH as f32, COVER as f32);
            let is_cut = self.fades_in.get() || self.fades_out.get();
            if is_cut {
                let clear = |fades: bool| neutral::black(if fades { 0.0 } else { 1.0 });
                // Whole ends have room for the ring.
                let start = if self.fades_in.get() { 0.0 } else { -RING };
                let end = if self.fades_out.get() { width } else { width + RING };
                snapshot.push_mask(gsk::MaskMode::Alpha);
                snapshot.append_linear_gradient(
                    &graphene::Rect::new(start, -RING, end - start, side + RING + BAR),
                    &graphene::Point::new(0.0, 0.0),
                    &graphene::Point::new(width, 0.0),
                    &[
                        gsk::ColorStop::new(0.0, clear(self.fades_in.get())),
                        gsk::ColorStop::new(20.0 / width, neutral::black(1.0)),
                        gsk::ColorStop::new(1.0 - side / width, neutral::black(1.0)),
                        gsk::ColorStop::new(1.0, clear(self.fades_out.get())),
                    ],
                );
                snapshot.pop();
            }
            self.parent_snapshot(snapshot);
            if let Some((at, has_ring, part)) = self.resume.get() {
                let x = (at as i32 * STEP) as f32;
                if has_ring {
                    let around = side + 2.0 * RING;
                    let area = graphene::Rect::new(x - RING, -RING, around, around);
                    let outline = gsk::RoundedRect::from_rect(area, 5.5);
                    snapshot.append_border(&outline, &[RING; 4], &[neutral::white(0.85); 4]);
                }
                if part > 0.0 {
                    let bar = |wide: f32| graphene::Rect::new(x, side + BAR - 2.0, wide, 2.0);
                    snapshot.append_color(&neutral::white(0.16), &bar(side));
                    snapshot.append_color(&neutral::white(0.82), &bar(side * part));
                }
            }
            if is_cut {
                snapshot.pop();
            }
        }
    }
}

glib::wrapper! {
    pub struct Strip(ObjectSubclass<imp::Strip>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Strip {
    pub fn new(pictures: &Rc<Pictures>, queue: &EarlierQueue) -> Self {
        let strip: Self = glib::Object::new();
        let imp = strip.imp();
        strip.set_valign(gtk::Align::Center);
        let whole = ((WIDTH + STEP - COVER) / STEP) as usize;
        let shown = queue.in_sight(whole);
        imp.fades_in.set(shown.start > 0);
        imp.fades_out.set(shown.len() > whole);
        let mut resume = None;
        for (at, album) in queue.albums.iter().enumerate().take(shown.end).skip(shown.start) {
            let cover = CoverView::sized(pictures, COVER);
            cover.show(album.cover.as_ref(), "segno-music-symbolic");
            cover.set_tooltip_text(Some(&format!("{} · {}", album.title, album.artist_name)));
            if queue.finished || at < queue.resume {
                cover.set_opacity(PLAYED);
            } else if at == queue.resume {
                let part = queue.done as f32 / album.song_count.max(1) as f32;
                resume = Some((at - shown.start, queue.albums.len() > 1, part.min(1.0)));
            }
            cover.set_parent(&strip);
        }
        imp.resume.set(resume);
        strip
    }
}
