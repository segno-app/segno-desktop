//! A cover with everything that stands on it: its rating, whether it plays or how much of it was heard, and ▶. It
//! alone decides which of them show (docs/design-guide.md, section 4).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::prelude::*;

use super::{
    cover::CoverView,
    marks::{Mark, Marks, SMALLEST},
    play::{Corner, RowPlay},
};
use crate::{
    pictures::{Picture, Pictures},
    state::State,
    thing::{self, Thing},
    words,
};

pub struct MarkedCover {
    pub widget: gtk::Overlay,
    pub cover: CoverView,
    marks: Marks,
    /// ▶ on a cover with marks, and on a smaller one in a row.
    corner: Rc<Corner>,
    small: RowPlay,
    thing: RefCell<Option<Thing>>,
    has_marks: Cell<bool>,
    /// In a row, with a side of its own.
    is_small: Cell<bool>,
    /// On Home every album there has 4 or 5, so the rating says nothing.
    pub is_best_new: Cell<bool>,
    /// One of so many that all of them in 472 would take too much memory, or would not scroll smoothly. Set before `set`.
    pub is_one_of_many: Cell<bool>,
}

impl MarkedCover {
    /// `side` is 0 where the layout says how large it is. There it has marks.
    pub fn new(pictures: &Rc<Pictures>, side: i32, play: impl Fn() + 'static) -> Self {
        let cover = CoverView::new(pictures, Picture::Middle);
        let widget = gtk::Overlay::builder().child(&cover).has_tooltip(true).build();
        let marks = Marks::default();
        widget.add_overlay(&marks);
        let shown = marks.downgrade();
        widget.connect_query_tooltip(move |_, x, y, _, tooltip| {
            let words = shown.upgrade().and_then(|marks| marks.words_at(f64::from(x), f64::from(y)));
            tooltip.set_text(words.as_deref());
            words.is_some()
        });
        let play = Rc::new(play);
        let plays = play.clone();
        let small = RowPlay::new(&widget, move || plays());
        let corner = Corner::new(&widget, &marks, move || play());
        let (thing, has_marks, is_small, is_best_new) = Default::default();
        let is_one_of_many = Cell::default();
        let this = Self {
            widget,
            cover,
            marks,
            corner,
            small,
            thing,
            has_marks,
            is_small,
            is_best_new,
            is_one_of_many,
        };
        this.set_side(side);
        this
    }

    pub fn set_side(&self, side: i32) {
        if side > 0 {
            self.cover.set_side(side);
            self.widget.set_halign(gtk::Align::Center);
            self.widget.set_valign(gtk::Align::Center);
            self.small.set_side(side);
        }
        self.is_small.set(side > 0);
        self.has_marks.set(side == 0 || side >= SMALLEST);
        self.show_play();
    }

    /// `mark` follows it.
    pub fn set(&self, thing: &Thing) {
        let same = self.thing.borrow().as_ref().is_some_and(|before| before.is_same(thing));
        self.cover.set_shape(thing, true);
        // A song's cover opens no page.
        let opens_sharp = !matches!(thing, Thing::Song(_)) && !self.is_one_of_many.get();
        self.cover.set_picture(if self.is_small.get() && !opens_sharp {
            Picture::Small
        } else {
            Picture::Middle
        });
        if same {
            self.cover.show(thing.cover(), thing.symbol());
        } else {
            self.cover.show_other(thing.cover(), thing.symbol());
        }
        self.thing.replace(Some(thing.clone()));
        self.show_play();
    }

    /// An artist has none.
    fn show_play(&self) {
        let plays = !matches!(&*self.thing.borrow(), Some(Thing::Artist(_)));
        self.corner.button.set_visible(plays && self.has_marks.get());
        self.small.sign.set_visible(plays && !self.has_marks.get());
    }

    /// What can change without the thing itself. Gives the words of the marks, for a screen reader.
    pub fn mark(&self, state: &State) -> Vec<String> {
        let thing = self.thing.borrow();
        let Some(thing) = &*thing else { return Vec::new() };
        let start = thing.start(state);
        self.corner.say(start);
        self.small.say(start);
        let (rating, heard) = match thing {
            Thing::Album(album) => (state.rating(album), thing::worth_a_mark(album)),
            _ => (0, None),
        };
        let mark = if thing.is_now(state) {
            Some(Mark::Playing(state.playing()))
        } else {
            heard.filter(|_| self.has_marks.get()).map(Mark::Unfinished)
        };
        let mut said = Vec::new();
        said.extend((rating > 0).then(|| words::stars(rating)));
        said.extend(mark.as_ref().map(Mark::words));
        let is_artist = matches!(thing, Thing::Artist(_));
        self.marks.show(if self.is_best_new.get() { 0 } else { rating }, mark.filter(|_| !is_artist));
        said
    }
}
