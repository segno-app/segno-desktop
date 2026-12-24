//! An album, artist or playlist as a cover with or without words. A click opens it, its ▶ plays it, and it has the
//! menu every such thing has. A button of its own, because the marks on the cover are the same everywhere.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

use gtk::{glib, pango, prelude::*, subclass::prelude::*};

use super::grid::RowView;
use super::{ahead, marked::MarkedCover};
use crate::{
    context::Context,
    drag, menu,
    state::{About, State},
    thing::Thing,
    words,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The cover alone. Best New has no stars.
    Bare { best_new: bool },
    /// The large cover on Home.
    Large,
    /// With name and artist below, and the year if asked for.
    Below { year: bool },
    /// With the words beside it. `counted`: an artist's say how many albums there are.
    Beside { cover: i32, counted: bool },
    /// An artist: the name under the middle of the picture.
    Round,
}

impl Look {
    /// The cover has no marks. What plays has its glyph before the name.
    fn has_glyph(self) -> bool {
        matches!(self, Self::Beside { .. } | Self::Round)
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Tile {
        pub context: OnceCell<Rc<Context>>,
        pub look: Cell<Option<Look>>,
        pub thing: RefCell<Option<Thing>>,
        pub cover: OnceCell<MarkedCover>,
        /// Before the name, where there is no mark on the cover.
        pub glyph: gtk::Image,
        pub title: gtk::Label,
        pub subtitle: gtk::Label,
        pub year: gtk::Label,
        /// The key that opens it, on the best match in Search.
        pub key: RefCell<Option<adw::ShortcutLabel>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tile {
        const NAME: &'static str = "SegnoTile";
        type Type = super::Tile;
        type ParentType = gtk::Button;
    }

    impl ObjectImpl for Tile {}
    impl WidgetImpl for Tile {}
    impl ButtonImpl for Tile {
        fn clicked(&self) {
            self.obj().open();
        }
    }
}

glib::wrapper! {
    pub struct Tile(ObjectSubclass<imp::Tile>)
        @extends gtk::Button, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl Tile {
    pub fn new(context: &Rc<Context>, look: Look) -> Self {
        let tile: Self = glib::Object::new();
        let imp = tile.imp();
        let _ = imp.context.set(context.clone());
        imp.look.set(Some(look));
        tile.add_css_class("flat");
        tile.add_css_class("tile");
        inside_first(tile.upcast_ref());
        tile.build(look);

        let thing = tile.downgrade();
        menu::attach(&tile, context, move |_, _| {
            Some((thing.upgrade()?.imp().thing.borrow().clone()?, None))
        });
        let dragged = tile.downgrade();
        drag::source(&tile, context, move || drag::Load::of(vec![dragged.upgrade()?.thing()?]));
        context.state.on(About::Live, &tile, |tile, state| tile.mark(state));
        context.state.on(About::Ratings, &tile, |tile, state| tile.mark(state));
        tile
    }

    /// See `MarkedCover::is_one_of_many`.
    pub fn make_one_of_many(&self) {
        self.imp().cover.get().inspect(|cover| cover.is_one_of_many.set(true));
    }

    pub fn open(&self) {
        let imp = self.imp();
        if let (Some(thing), Some(cover)) = (self.thing(), imp.cover.get()) {
            self.context().open_from(&thing, &cover.cover);
        }
    }

    /// Whether Return opens it.
    pub fn set_best(&self, is_best: bool) {
        let key = &self.imp().key;
        if key.borrow().is_some() == is_best {
            return;
        }
        if is_best {
            let label = return_sign();
            self.child().and_downcast::<gtk::Box>().inspect(|all| all.append(&label));
            key.replace(Some(label));
            self.add_css_class("best");
        } else {
            _ = key.take().map(|label| label.unparent());
            self.remove_css_class("best");
        }
        self.mark(&self.context().state);
    }

    fn build(&self, look: Look) {
        let imp = self.imp();
        let pictures = &self.context().pictures;
        let tile = self.downgrade();
        ahead::read(self, pictures, move || tile.upgrade()?.thing()?.cover().cloned());
        let tile = self.downgrade();
        let play = move || {
            let Some(tile) = tile.upgrade() else { return };
            _ = tile.thing().inspect(|thing| tile.context().play(thing));
        };
        let side = if let Look::Beside { cover, .. } = look { cover } else { 0 };
        let cover = MarkedCover::new(pictures, side, play);
        cover.is_best_new.set(look == Look::Bare { best_new: true });
        if look == Look::Large {
            cover.cover.lift();
        }
        let over = cover.widget.clone();
        let _ = imp.cover.set(cover);

        for (label, class) in [(&imp.title, "heading"), (&imp.subtitle, "caption"), (&imp.year, "caption")] {
            label.add_css_class(class);
            label.set_xalign(0.0);
        }
        for label in [&imp.title, &imp.subtitle] {
            label.set_ellipsize(pango::EllipsizeMode::End);
            // As wide as the cover, whatever stands in it.
            label.set_max_width_chars(1);
        }
        imp.title.set_hexpand(true);
        imp.subtitle.add_css_class("dim-label");
        imp.year.add_css_class("dim-label");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        let first = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        imp.glyph.set_visible(false);
        first.append(&imp.glyph);
        first.append(&imp.title);
        if look == Look::Round {
            // As wide as the name, so that it stands in the middle.
            imp.title.set_max_width_chars(-1);
            first.set_halign(gtk::Align::Center);
            let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
            all.append(&over);
            all.append(&first);
            return self.set_child(Some(&all));
        }
        words.append(&first);
        let second = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        // Only as long as the text, so that the year follows it.
        imp.subtitle.set_max_width_chars(-1);
        second.append(&imp.subtitle);
        second.append(&imp.year);
        words.append(&second);
        match look {
            Look::Bare { .. } | Look::Large => self.set_child(Some(&over)),
            Look::Below { .. } => {
                let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
                all.append(&over);
                all.append(&words);
                self.set_child(Some(&all));
            }
            Look::Beside { .. } => {
                self.add_css_class("beside");
                words.set_valign(gtk::Align::Center);
                let all = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                all.append(&over);
                all.append(&words);
                self.set_child(Some(&all));
            }
            Look::Round => {}
        }
    }

    #[expect(clippy::expect_used, reason = "set in new, before anything else can call this")]
    fn context(&self) -> &Rc<Context> {
        self.imp().context.get().expect("set in new")
    }

    /// Where it stands and what it shows, to find it again.
    pub fn spot(&self) -> Option<Spot> {
        let around = self.parent()?;
        let in_list = around.parent().is_some_and(|row| row.is::<RowView>());
        Some(Spot { tile: self.downgrade(), thing: self.thing()?, around: around.downgrade(), in_list })
    }

    pub fn thing(&self) -> Option<Thing> {
        self.imp().thing.borrow().clone()
    }

    pub fn set(&self, thing: &Thing) {
        let imp = self.imp();
        if imp.thing.borrow().as_ref() == Some(thing) {
            return self.mark(&self.context().state);
        }
        let look = imp.look.get();
        let Some(cover) = imp.cover.get() else { return };
        cover.set(thing);
        imp.title.set_label(thing.title());
        let subtitle = match (look, thing) {
            (Some(Look::Beside { counted: true, .. }), Thing::Artist(artist)) => {
                words::albums(artist.album_count)
            }
            _ => thing.subtitle(),
        };
        let year = match (look, thing) {
            (Some(Look::Below { year: true } | Look::Beside { .. }), Thing::Album(album)) => {
                album.first_year()
            }
            _ => None,
        };
        imp.year.set_label(&year.map(|year| format!(" · {year}")).unwrap_or_default());
        imp.year.set_visible(year.is_some());
        imp.subtitle.set_visible(!subtitle.is_empty());
        imp.subtitle.set_label(&subtitle);
        imp.thing.replace(Some(thing.clone()));
        self.mark(&self.context().state);
    }

    pub fn name_in_tooltip(&self, named: bool) {
        let words =
            self.thing().filter(|_| named).map(|thing| format!("{}\n{}", thing.title(), thing.subtitle()));
        self.set_tooltip_text(words.as_deref());
    }

    /// What can change without the thing itself: stars, playing, unfinished.
    fn mark(&self, state: &State) {
        let imp = self.imp();
        let thing = imp.thing.borrow();
        let Some(thing) = &*thing else { return };
        let playing = thing.is_now(state).then(|| state.playing());
        if imp.look.get().is_some_and(Look::has_glyph) {
            // Under a cover the name stays white, and so does an artist's: the glyph is enough.
            if playing.is_some() && !matches!(thing, Thing::Artist(_)) {
                imp.title.add_css_class("accent")
            } else {
                imp.title.remove_css_class("accent")
            }
            imp.glyph.set_visible(playing.is_some());
            playing.iter().for_each(|playing| playing.show_in(&imp.glyph));
        }
        let mut words = vec![thing.title().to_owned(), imp.subtitle.label().into()];
        if imp.key.borrow().is_some() {
            words.insert(1, words::OPENS_WITH_RETURN.into());
        }
        words.extend(imp.cover.get().map(|cover| cover.mark(state)).unwrap_or_default());
        words.retain(|words| !words.is_empty());
        self.update_property(&[gtk::accessible::Property::Label(&words.join(", "))]);
    }
}

/// Stands at the end of what Return opens.
pub fn return_sign() -> adw::ShortcutLabel {
    let sign = adw::ShortcutLabel::new("Return");
    sign.set_valign(gtk::Align::Center);
    sign
}

/// A `GtkButton` takes a press before what is inside it does. Here ▶ comes first.
pub fn inside_first(button: &gtk::Button) {
    let controllers = button.observe_controllers();
    for click in
        (0..controllers.n_items()).filter_map(|at| controllers.item(at)?.downcast::<gtk::GestureClick>().ok())
    {
        click.set_propagation_phase(gtk::PropagationPhase::Bubble);
    }
}

/// A tile that had the focus. After a change of columns another one can show the same thing.
#[derive(Debug)]
pub struct Spot {
    tile: glib::WeakRef<Tile>,
    thing: Thing,
    around: glib::WeakRef<gtk::Widget>,
    /// In a row of a long list, of which it can be any afterwards. A shelf keeps its tiles together.
    in_list: bool,
}

impl Spot {
    /// Gives the focus back once the rows in `within` have settled, unless something else took it meanwhile. `done` is
    /// called afterwards, but not if `within` was hidden before.
    pub fn focus_soon(self: Rc<Self>, within: &gtk::Widget, done: impl Fn() + 'static) {
        let (before, frames) = (glib::WeakRef::<gtk::Widget>::new(), Cell::new(0));
        within.add_tick_callback(move |within, _| {
            if !within.is_mapped() {
                return glib::ControlFlow::Break;
            }
            frames.set(frames.get() + 1);
            let focus = within.root().and_then(|root| root.focus());
            // The old rows are still there at first. When they go, the window looks for another focus itself.
            if frames.get() < 3 {
                before.set(focus.as_ref());
                return glib::ControlFlow::Continue;
            }
            if focus != before.upgrade() {
                done();
                return glib::ControlFlow::Break;
            }
            let same = self.tile.upgrade().filter(|tile| tile.is_mapped() && self.is_shown_by(tile));
            if same.or_else(|| self.find(within)).is_some_and(|tile| tile.grab_focus()) {
                done();
                return glib::ControlFlow::Break;
            }
            if frames.get() < 12 {
                return glib::ControlFlow::Continue;
            }
            // A narrower shelf shows fewer at once.
            let shelf = self.around.upgrade().filter(|around| !self.in_list && around.is_mapped());
            shelf.as_ref().unwrap_or(within).child_focus(gtk::DirectionType::TabForward);
            done();
            glib::ControlFlow::Break
        });
    }

    fn is_shown_by(&self, tile: &Tile) -> bool {
        tile.thing().is_some_and(|shown| shown.is_same(&self.thing))
    }

    /// The tile that shows it at this place. The same album can stand in several shelves, and an artist in a shelf
    /// and in the list below it.
    fn find(&self, within: &gtk::Widget) -> Option<Tile> {
        if !within.is_mapped() {
            return None;
        }
        if let Some(tile) = within.downcast_ref::<Tile>() {
            let around = tile.parent()?;
            let fits = if self.in_list {
                around.parent().is_some_and(|row| row.is::<RowView>())
            } else {
                self.around.upgrade().is_none_or(|before| before == around)
            };
            return Some(tile.clone()).filter(|tile| fits && self.is_shown_by(tile));
        }
        std::iter::successors(within.first_child(), WidgetExt::next_sibling)
            .find_map(|child| self.find(&child))
    }
}
