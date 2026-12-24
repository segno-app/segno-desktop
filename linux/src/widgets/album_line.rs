//! "Devin Townsend · 2021 · 39m" under an album's name. Without room for all of it the year goes first, then the end of
//! the artist's name. The length stays whole.

use gtk::{glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};

mod imp {
    use super::*;

    /// Which of several labels gives way, no stock layout can say.
    #[derive(Default)]
    pub struct AlbumLine {
        pub artist: gtk::Label,
        pub year: gtk::Label,
        pub length: gtk::Label,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AlbumLine {
        const NAME: &'static str = "SegnoAlbumLine";
        type Type = super::AlbumLine;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for AlbumLine {
        fn constructed(&self) {
            self.parent_constructed();
            self.artist.set_ellipsize(pango::EllipsizeMode::End);
            self.artist.set_xalign(0.0);
            for label in [&self.artist, &self.year, &self.length] {
                label.set_parent(&*self.obj());
            }
        }

        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for AlbumLine {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let [artist, year, length] =
                [&self.artist, &self.year, &self.length].map(|label| label.measure(orientation, -1));
            if orientation == gtk::Orientation::Vertical {
                (artist.0.max(length.0), artist.1.max(length.1), -1, -1)
            } else {
                (artist.0 + length.1, artist.1 + year.1 + length.1, -1, -1)
            }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let wide = |label: &gtk::Label| label.measure(gtk::Orientation::Horizontal, -1).1;
            let (artist, year, length) = (wide(&self.artist), wide(&self.year), wide(&self.length));
            let has_year = artist + year + length <= width;
            self.year.set_child_visible(has_year);
            let artist = artist.min((width - length).max(0));
            let year = if has_year { year } else { 0 };
            place(&self.artist, 0, artist, height);
            if has_year {
                place(&self.year, artist, year, height);
            }
            place(&self.length, artist + year, length, height);
        }
    }

    fn place(label: &gtk::Label, x: i32, width: i32, height: i32) {
        label.allocate(
            width,
            height,
            -1,
            Some(gsk::Transform::new().translate(&graphene::Point::new(x as f32, 0.0))),
        );
    }
}

glib::wrapper! {
    pub struct AlbumLine(ObjectSubclass<imp::AlbumLine>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for AlbumLine {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl AlbumLine {
    /// `year` and `artist` may be unknown, and are left out then.
    pub fn show(&self, artist: &str, year: Option<i32>, length: &str) {
        let imp = self.imp();
        let after = |is_first: bool, words: String| if is_first { words } else { format!(" · {words}") };
        imp.artist.set_label(artist);
        imp.year.set_label(&year.map(|year| after(artist.is_empty(), year.to_string())).unwrap_or_default());
        imp.length.set_label(&after(artist.is_empty() && year.is_none(), length.to_owned()));
    }
}
