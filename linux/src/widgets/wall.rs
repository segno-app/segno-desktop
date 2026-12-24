//! A large cover with two rows of small ones beside it which end where it ends. All of them grow with the width, and
//! the gaps stay (REQ-BRW-02). `GtkBox` cannot do it: the width of each part depends on the other.

use std::cell::OnceCell;

use gtk::{glib, prelude::*, subclass::prelude::*};

use super::tiles::Tiles;

/// Between the small covers, both ways.
pub const GAP: i32 = 14;
/// The heading over the small covers, the space below it, and the gap between the rows.
const OVER_ROWS: i32 = 34 + 8 + GAP;
/// Between the large cover and the rest.
const BESIDE: i32 = 24;
/// Above what the large cover and the shelf beside it need. Narrower, the small ones stand alone.
const WITH_LARGE: i32 = 540;
const LEAST: i32 = 76;
const MOST: i32 = 104;
/// With so many side by side the covers grow, until they are as large as they get.
const ENOUGH: i32 = 10;

/// How wide a small cover is, and how many stand side by side, when everything together is `width` wide.
fn divide(width: i32) -> (i32, i32) {
    let free = width - OVER_ROWS - BESIDE + GAP;
    // The large cover is as wide as two small ones and what is over them.
    let side = |columns: i32| (free - GAP * columns) / (columns + 2);
    let columns = ((free - 2 * LEAST) / (LEAST + GAP)).clamp(1, ENOUGH);
    if side(columns) <= MOST {
        return (side(columns).max(1), columns);
    }
    let columns = (free - 2 * MOST + MOST + GAP - 1) / (MOST + GAP);
    (side(columns).min(MOST), columns)
}

fn large(small: i32) -> i32 {
    2 * small + OVER_ROWS
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Wall {
        pub large: OnceCell<gtk::Widget>,
        pub small: OnceCell<gtk::Widget>,
        /// The small covers in it. The first is the same as the large one, and shown where that has no room.
        pub tiles: OnceCell<Tiles>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Wall {
        const NAME: &'static str = "SegnoWall";
        type Type = super::Wall;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Wall {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Wall {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                return (0, large(LEAST), -1, -1);
            }
            let Some(rows) = self.small.get() else { return (0, 0, -1, -1) };
            let height = if for_size >= WITH_LARGE {
                large(divide(for_size).0)
            } else {
                self.tiles.get().inspect(|tiles| {
                    tiles.decide(None);
                    tiles.skip(0);
                });
                rows.measure(orientation, for_size).1
            };
            (height, height, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (Some(cover), Some(rows), Some(tiles)) =
                (self.large.get(), self.small.get(), self.tiles.get())
            else {
                return;
            };
            let mut left = 0;
            let decided = (width >= WITH_LARGE).then(|| divide(width));
            cover.set_child_visible(decided.is_some());
            tiles.decide(decided.map(|(side, columns)| (side, columns as usize)));
            // The large cover is the first of them.
            let has_others = tiles.skip(usize::from(decided.is_some()));
            rows.set_child_visible(has_others);
            if let Some((small, _)) = decided {
                let side = large(small);
                place(cover, 0, side, side);
                left = side + BESIDE;
            }
            if rows.is_visible() && has_others {
                place(rows, left, width - left, height);
            }
        }
    }

    fn place(widget: &gtk::Widget, left: i32, width: i32, height: i32) {
        // Not measured since the last change, GTK would complain.
        widget.measure(gtk::Orientation::Horizontal, -1);
        widget.measure(gtk::Orientation::Vertical, width);
        widget.size_allocate(&gtk::Allocation::new(left, 0, width, height), -1);
    }
}

glib::wrapper! {
    pub struct Wall(ObjectSubclass<imp::Wall>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Wall {
    pub fn new(large: &impl IsA<gtk::Widget>, small: &impl IsA<gtk::Widget>, tiles: &Tiles) -> Self {
        let wall: Self = glib::Object::new();
        large.set_parent(&wall);
        small.set_parent(&wall);
        let _ = wall.imp().large.set(large.clone().upcast());
        let _ = wall.imp().small.set(small.clone().upcast());
        let _ = wall.imp().tiles.set(tiles.clone());
        wall
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_grow_and_gaps_stay() {
        assert_eq!(
            [540, 936, 1232, 1400, 1600].map(divide),
            [(86, 3), (85, 7), (85, 10), (99, 10), (97, 12)]
        );
        for width in 504..4_000 {
            let (small, columns) = divide(width);
            assert!((LEAST..=MOST).contains(&small), "{width}: {small}");
            let used = large(small) + BESIDE + columns * (small + GAP) - GAP;
            assert!((0..columns + 2).contains(&(width - used)), "{width}: {used}");
        }
    }
}
