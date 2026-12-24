//! A page between its margins, which follow its width. A property set after the layout would come some pictures late,
//! and a stock widget has no margins that depend on the width.

use std::cell::OnceCell;

use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};

use crate::pages;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Sides {
        pub page: OnceCell<gtk::Widget>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Sides {
        const NAME: &'static str = "SegnoSides";
        type Type = super::Sides;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Sides {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Sides {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let Some(page) = self.page.get() else { return (0, 0, -1, -1) };
            if orientation == gtk::Orientation::Horizontal {
                let (least, natural, ..) = page.measure(orientation, -1);
                let sides = 2 * pages::margin(&*self.obj(), least);
                return (least + sides, natural + sides, -1, -1);
            }
            let inner = if for_size < 0 { -1 } else { self.inner(page, for_size) };
            let (least, natural, ..) = page.measure(orientation, inner);
            (least, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let Some(page) = self.page.get() else { return };
            let start = pages::margin(&*self.obj(), width) as f32;
            let place = gsk::Transform::new().translate(&graphene::Point::new(start, 0.0));
            page.allocate(self.inner(page, width), height, -1, Some(place));
        }
    }

    impl Sides {
        /// How wide the page in it is. GTK complains about less than it needs.
        fn inner(&self, page: &gtk::Widget, width: i32) -> i32 {
            let least = page.measure(gtk::Orientation::Horizontal, -1).0;
            (width - 2 * pages::margin(&*self.obj(), width)).max(least)
        }
    }
}

glib::wrapper! {
    pub struct Sides(ObjectSubclass<imp::Sides>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Sides {
    pub fn new(page: &impl IsA<gtk::Widget>) -> Self {
        let sides: Self = glib::Object::new();
        page.set_parent(&sides);
        let _ = sides.imp().page.set(page.clone().upcast());
        sides
    }
}
