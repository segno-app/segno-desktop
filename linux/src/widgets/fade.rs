//! Lets a list run out at its lower end, as long as there is more below. No stock widget does.

use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};

use crate::theme::neutral;

pub const HEIGHT: f32 = 56.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Fade {
        pub place: std::cell::OnceCell<gtk::Adjustment>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Fade {
        const NAME: &'static str = "SegnoFade";
        type Type = super::Fade;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Fade {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Fade {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let below = self.place.get().map_or(0.0, |at| at.upper() - at.page_size() - at.value()) as f32;
            if below < 1.0 {
                return self.parent_snapshot(snapshot);
            }
            let (width, height) = (self.obj().width() as f32, self.obj().height() as f32);
            // The last bit of the way it goes, so that nothing jumps at the end.
            let left = 1.0 - (below / HEIGHT).min(1.0);
            let shade = neutral::black;
            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_linear_gradient(
                &graphene::Rect::new(0.0, 0.0, width, height),
                &graphene::Point::new(0.0, height - HEIGHT),
                &graphene::Point::new(0.0, height),
                &[gsk::ColorStop::new(0.0, shade(1.0)), gsk::ColorStop::new(1.0, shade(left))],
            );
            snapshot.pop();
            self.parent_snapshot(snapshot);
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct Fade(ObjectSubclass<imp::Fade>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Fade {
    pub fn new(scroller: &gtk::ScrolledWindow) -> Self {
        let fade: Self = glib::Object::new();
        scroller.set_parent(&fade);
        fade.set_vexpand(true);
        let place = scroller.vadjustment();
        let weak = fade.downgrade();
        place.connect_value_changed(move |_| _ = weak.upgrade().map(|fade| fade.queue_draw()));
        let weak = fade.downgrade();
        place.connect_changed(move |_| _ = weak.upgrade().map(|fade| fade.queue_draw()));
        let _ = fade.imp().place.set(place);
        fade
    }
}
