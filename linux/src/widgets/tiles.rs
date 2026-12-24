//! Equal tiles that fill the width exactly: the first begins at the left edge, the last ends at the right one. A shelf
//! pages through them. `GtkFlowBox` leaves a ragged right edge, and `GtkGridView` has neither headings nor pages.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{glib, graphene, gsk, subclass::prelude::*};

use crate::pages;

/// How the tiles are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shape {
    /// The width a tile should have, about.
    pub target: i32,
    pub gap: i32,
    pub row_gap: i32,
    /// So many rows make a page. 0: all of them are shown.
    pub rows: usize,
    /// 0: as many as fit.
    pub columns: usize,
}

impl Shape {
    pub fn columns_in(&self, width: i32) -> usize {
        if self.columns > 0 {
            return self.columns;
        }
        let columns = f64::from(width + self.gap) / f64::from(self.target + self.gap);
        columns.round().max(1.0) as usize
    }

    /// Of all rows that a page shows, when one is `row` high.
    fn height(&self, tiles: usize, columns: usize, row: i32) -> i32 {
        let rows = tiles.div_ceil(columns);
        let rows = if self.rows > 0 { rows.min(self.rows) } else { rows } as i32;
        rows * row + (rows - 1).max(0) * self.row_gap
    }

    /// How wide the tiles are, and how many stand side by side.
    pub fn fit(&self, width: i32) -> (i32, usize) {
        let columns = self.columns_in(width);
        let side = (width - self.gap * (columns as i32 - 1)) / columns as i32;
        (side.max(1), columns)
    }
}

type Paged = Box<dyn Fn(usize, usize)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Tiles {
        pub shape: Cell<Shape>,
        /// On a narrow page. A property set after the layout would come some pictures late.
        pub narrow: Cell<Option<Shape>>,
        /// So many at the beginning are not shown.
        pub skipped: Cell<usize>,
        /// How wide the tiles are, and how many stand side by side, when something else decides that.
        pub decided: Cell<Option<(i32, usize)>>,
        /// The page in view. In the middle of a movement it is a fraction.
        pub page: Cell<f64>,
        pub wanted: Cell<usize>,
        pub pages: Cell<usize>,
        pub paged: RefCell<Option<Rc<Paged>>>,
        pub moving: RefCell<Option<adw::TimedAnimation>>,
        /// How much higher than wide a row of tiles was last. Rows that share this keep their height while empty.
        pub taller: OnceCell<Rc<Cell<i32>>>,
        /// The width whose height was asked for once more.
        pub measured_again: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tiles {
        const NAME: &'static str = "SegnoTiles";
        type Type = super::Tiles;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Tiles {
        fn dispose(&self) {
            self.obj().clear();
        }
    }

    impl WidgetImpl for Tiles {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                return (0, self.shape.get().target, -1, -1);
            }
            let children = self.shown();
            let width = if for_size > 0 { for_size } else { self.shape.get().target };
            let shape = self.shape_in(width);
            let (side, columns) = self.fit(width);
            if let Some(taller) = self.taller.get().filter(|_| children.is_empty()) {
                let height = side + taller.get();
                return (height, height, -1, -1);
            }
            let height = shape.height(children.len(), columns, height(&children, side));
            (height, height, -1, -1)
        }

        fn size_allocate(&self, width: i32, given: i32, _baseline: i32) {
            let shape = self.shape_in(width);
            let children = self.shown();
            self.obj()
                .children()
                .iter()
                .take(self.skipped.get())
                .for_each(|child| child.set_child_visible(false));
            let (side, columns) = self.fit(width);
            let high = height(&children, side);
            if let Some(taller) = self.taller.get().filter(|_| !children.is_empty()) {
                taller.set(high - side);
            }
            // GTK takes two widths with the same height to mean that every width between them has it too. With one
            // column more or less that is wrong. Asking again makes it forget.
            let is_wrong = !children.is_empty() && given != shape.height(children.len(), columns, high);
            if is_wrong && self.measured_again.replace(width) != width {
                let tiles = self.obj().downgrade();
                // Not in the middle of a layout.
                glib::idle_add_local_once(move || _ = tiles.upgrade().map(|tiles| tiles.queue_resize()));
            } else if !is_wrong {
                self.measured_again.set(0);
            }
            let on_page = if shape.rows > 0 { columns * shape.rows } else { usize::MAX };
            let pages = children.len().div_ceil(on_page).max(1);
            if self.pages.replace(pages) != pages {
                self.wanted.set(self.wanted.get().min(pages - 1));
                self.page.set(self.page.get().min((pages - 1) as f64));
                self.tell();
            }
            let step = if columns > 1 { f64::from(width - side) / (columns - 1) as f64 } else { 0.0 };
            for (index, child) in children.iter().enumerate() {
                let (page, place) = (index / on_page, index % on_page);
                let away = page as f64 - self.page.get();
                child.set_child_visible(away.abs() < 1.0);
                if away.abs() >= 1.0 {
                    continue;
                }
                let across = (place % columns) as f64 * step + away * f64::from(width + shape.gap);
                let down = (place / columns) as i32 * (high + shape.row_gap);
                let place = graphene::Point::new(across.round() as f32, down as f32);
                // Not measured since the last change, GTK would complain.
                child.measure(gtk::Orientation::Horizontal, -1);
                child.allocate(side, high, -1, Some(gsk::Transform::new().translate(&place)));
            }
        }
    }

    impl Tiles {
        pub fn fit(&self, width: i32) -> (i32, usize) {
            self.decided.get().unwrap_or_else(|| self.shape_in(width).fit(width))
        }

        fn shape_in(&self, width: i32) -> Shape {
            let is_narrow = pages::is_narrow(&*self.obj(), width + 2 * pages::MARGIN);
            self.narrow.get().filter(|_| is_narrow).unwrap_or(self.shape.get())
        }

        fn shown(&self) -> Vec<gtk::Widget> {
            self.obj().children().into_iter().skip(self.skipped.get()).collect()
        }

        pub fn tell(&self) {
            let Some(paged) = self.paged.borrow().clone() else { return };
            let (page, pages) = (self.wanted.get(), self.pages.get());
            // Not in the middle of a layout.
            glib::idle_add_local_once(move || paged(page, pages));
        }
    }

    fn height(children: &[gtk::Widget], side: i32) -> i32 {
        let high = |child: &gtk::Widget| {
            // GTK also asks about widths that never come.
            let least = child.measure(gtk::Orientation::Horizontal, -1).0;
            child.measure(gtk::Orientation::Vertical, side.max(least)).1
        };
        children.iter().map(high).max().unwrap_or(0)
    }
}

glib::wrapper! {
    pub struct Tiles(ObjectSubclass<imp::Tiles>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Tiles {
    pub fn new(shape: Shape) -> Self {
        let tiles: Self = glib::Object::new();
        tiles.imp().shape.set(shape);
        tiles
    }

    pub fn set_shape(&self, shape: Shape) {
        if self.imp().shape.replace(shape) != shape {
            self.queue_resize();
        }
    }

    /// Its arrangement on a narrow page.
    pub fn set_narrow(&self, shape: Shape) {
        if self.imp().narrow.replace(Some(shape)) != Some(shape) {
            self.queue_resize();
        }
    }

    /// How many stand side by side in this width.
    pub fn columns_in(&self, width: i32) -> usize {
        self.imp().fit(width).1
    }

    /// For a parent that shows the first ones elsewhere, while it measures or allocates. Whether others are left.
    pub fn skip(&self, tiles: usize) -> bool {
        self.imp().skipped.set(tiles);
        self.children().len() > tiles
    }

    /// For a parent that decides about the tiles, while it allocates. `None`: they fill the width by themselves.
    pub fn decide(&self, side_and_columns: Option<(i32, usize)>) {
        self.imp().decided.set(side_and_columns);
    }

    /// Keeps its height without tiles, as long as other rows with the same `taller` have some.
    pub fn keep_height(&self, taller: &Rc<Cell<i32>>) {
        let _ = self.imp().taller.set(taller.clone());
    }

    pub fn children(&self) -> Vec<gtk::Widget> {
        std::iter::successors(self.first_child(), WidgetExt::next_sibling).collect()
    }

    pub fn append(&self, child: &impl IsA<gtk::Widget>) {
        child.set_parent(self);
    }

    pub fn clear(&self) {
        while let Some(child) = self.first_child() {
            child.unparent();
        }
    }

    /// `then` gets the page and the number of pages, whenever one of them changes.
    pub fn connect_paged(&self, then: impl Fn(usize, usize) + 'static) {
        self.imp().paged.replace(Some(Rc::new(Box::new(then))));
        self.imp().tell();
    }

    pub fn turn(&self, by: isize) {
        let imp = self.imp();
        let to = imp.wanted.get().saturating_add_signed(by).min(imp.pages.get().saturating_sub(1));
        imp.wanted.set(to);
        imp.tell();
        let this = self.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |page| {
            let Some(this) = this.upgrade() else { return };
            this.imp().page.set(page);
            // Whole pages need no clipping, which would cut the focus ring.
            let clip = if page.fract() == 0.0 { gtk::Overflow::Visible } else { gtk::Overflow::Hidden };
            this.set_overflow(clip);
            this.queue_allocate();
        });
        let moving = adw::TimedAnimation::new(self, imp.page.get(), to as f64, 260, target);
        moving.play();
        if let Some(before) = imp.moving.replace(Some(moving)) {
            before.pause();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_width() {
        let shape = Shape { target: 148, gap: 24, ..Shape::default() };
        // A window 1280 wide with margins of 24.
        assert_eq!(shape.fit(1232), (155, 7));
        assert_eq!(shape.fit(100), (100, 1));
        assert_eq!(Shape { columns: 3, ..shape }.fit(1232), (394, 3));
        let two = Shape { rows: 2, row_gap: 18, ..shape };
        assert_eq!([0, 5, 6, 40].map(|tiles| two.height(tiles, 5, 100)), [0, 100, 218, 218]);
    }
}
