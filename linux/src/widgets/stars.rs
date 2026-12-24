//! Five stars that set a rating. GNOME has no such control.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{AccessibleTristate, prelude::*};

use crate::{
    context::Context,
    state::{About, State},
    words,
};

/// The album and the rating its page was read with.
type Rated = Option<(String, u8)>;

#[derive(Clone)]
pub struct Stars {
    pub widget: gtk::Box,
    inner: Rc<Inner>,
}

struct Inner {
    album: RefCell<Rated>,
    shown: Cell<u8>,
    stars: Vec<gtk::Button>,
}

impl Stars {
    pub fn new(context: &Rc<Context>) -> Self {
        let widget = gtk::Box::builder().accessible_role(gtk::AccessibleRole::RadioGroup).build();
        widget.add_css_class("stars");
        widget.set_valign(gtk::Align::Center);
        let stars: Vec<_> = (1..=5_u8)
            .map(|_| gtk::Button::builder().accessible_role(gtk::AccessibleRole::Radio).build())
            .collect();
        let inner = Rc::new(Inner { album: RefCell::default(), shown: Cell::new(0), stars });
        for (star, count) in inner.stars.iter().zip(1_u8..) {
            star.add_css_class("flat");
            star.add_css_class("star");
            star.set_tooltip_text(Some(&words::stars(count)));
            star.update_property(&[gtk::accessible::Property::Label(&words::stars(count))]);
            let (weak, context) = (Rc::downgrade(&inner), context.clone());
            star.connect_clicked(move |_| {
                let Some(inner) = weak.upgrade() else { return };
                let was = inner.shown.get();
                // The same star again clears them.
                let rating = if was == count { 0 } else { count };
                if let Some((id, _)) = &*inner.album.borrow() {
                    context.client.rate(id, rating, was);
                }
            });
            let motion = gtk::EventControllerMotion::new();
            let weak = Rc::downgrade(&inner);
            motion.connect_enter(move |_, _, _| _ = weak.upgrade().map(|inner| inner.draw(count)));
            let weak = Rc::downgrade(&inner);
            motion.connect_leave(move |_| _ = weak.upgrade().map(|inner| inner.draw(inner.shown.get())));
            star.add_controller(motion);
            widget.append(star);
        }
        let kept = inner.clone();
        context.state.on(About::Ratings, &widget, move |_, state| kept.follow(state));
        widget.update_property(&[gtk::accessible::Property::Label("Rating")]);
        Self { widget, inner }
    }

    /// `rating` as it was read with the page.
    pub fn show(&self, state: &State, album: Option<(&str, u8)>) {
        self.widget.set_visible(album.is_some());
        self.inner.album.replace(album.map(|(id, rating)| (id.to_owned(), rating)));
        self.inner.follow(state);
    }
}

impl Inner {
    fn follow(&self, state: &State) {
        let rating = self.album.borrow().as_ref().map_or(0, |(id, read)| state.rating_of(id, *read));
        self.shown.set(rating);
        for (star, count) in self.stars.iter().zip(1..) {
            let is = if count == rating { AccessibleTristate::True } else { AccessibleTristate::False };
            star.update_state(&[gtk::accessible::State::Checked(is)]);
        }
        self.draw(rating);
    }

    fn draw(&self, rating: u8) {
        for (star, count) in self.stars.iter().zip(1..) {
            let on = count <= rating;
            star.set_icon_name(if on { "starred-symbolic" } else { "non-starred-symbolic" });
            if on { star.remove_css_class("off") } else { star.add_css_class("off") }
        }
    }
}
