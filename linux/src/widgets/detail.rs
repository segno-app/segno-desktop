//! The page of an album, artist or playlist: a large cover beside the words and the list, or above them in a narrow
//! window. The cover's size depends on the page's width and height, which no stock layout can say.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

use gtk::{glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};

use super::{cover::CoverView, facts::Facts, list::List, stars::Stars};
use crate::{context::Context, drag, menu, pages, pictures::Picture, thing::Thing};

/// How wide its cover gets.
const LARGEST: i32 = 400;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Detail {
        pub cover: OnceCell<CoverView>,
        pub words: OnceCell<gtk::Box>,
        pub buttons: OnceCell<gtk::Box>,
        pub more: OnceCell<gtk::ScrolledWindow>,
        pub list: OnceCell<gtk::Widget>,
        pub title: gtk::Label,
        pub narrow: Cell<bool>,
        /// How wide the title is.
        pub beside: Cell<i32>,
        /// Told when the page becomes narrow or wide.
        pub turned: OnceCell<Box<dyn Fn(bool)>>,
        pub thing: RefCell<Option<Thing>>,
        /// What the title has now.
        pub look: Cell<(&'static str, i32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Detail {
        const NAME: &'static str = "SegnoDetail";
        type Type = super::Detail;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Detail {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Detail {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            // It takes what the window gives.
            if orientation == gtk::Orientation::Horizontal { (300, 900, -1, -1) } else { (240, 600, -1, -1) }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let parts =
                (self.cover.get(), self.words.get(), self.buttons.get(), self.more.get(), self.list.get());
            let (Some(cover), Some(words), Some(buttons), Some(more), Some(list)) = parts else { return };
            let narrow = pages::is_narrow(&*self.obj(), width);
            let turned = self.narrow.replace(narrow) != narrow;
            let margin = pages::margin(&*self.obj(), width);
            let small = if width > 450 && height >= 360 { 160 } else { 112 };
            // The buttons beside it need theirs first.
            let most = width - 104 - buttons.measure(gtk::Orientation::Horizontal, -1).0;
            let large = (width * 42 / 100).min(height - 190).clamp(210, LARGEST).min(most).max(small);
            let side = if narrow { small } else { large };
            let beside = if narrow { width - 2 * margin - side - 16 } else { width - side - 104 };
            let resized = self.beside.replace(beside) != beside;
            if turned || (resized && self.title_look() != self.look.get()) {
                // What it changes needs a new layout, which cannot be asked for during one.
                let detail = self.obj().downgrade();
                glib::idle_add_local_once(move || {
                    let Some(detail) = detail.upgrade() else { return };
                    detail.imp().size_title();
                    detail.imp().turned.get().filter(|_| turned).inspect(|then| then(narrow));
                });
            }
            let high = |widget: &gtk::Widget, width: i32| {
                let width = width.max(widget.measure(gtk::Orientation::Horizontal, -1).0);
                // Room to scroll in is wanted by the scroller, not by what stands in it.
                match widget.downcast_ref::<gtk::ScrolledWindow>().map(gtk::ScrolledWindow::child) {
                    Some(None) => 0,
                    Some(Some(inside)) => inside.measure(gtk::Orientation::Vertical, width).1,
                    None => widget.measure(gtk::Orientation::Vertical, width).1,
                }
            };
            if narrow {
                let inner = width - 2 * margin;
                let words_high = high(words.upcast_ref(), beside);
                let top = side.max(words_high);
                place(cover.upcast_ref(), margin, 12, side, side);
                place(
                    words.upcast_ref(),
                    margin + side + 16,
                    12 + (top - words_high) / 2,
                    beside,
                    words_high,
                );
                let mut y = 12 + top + 16;
                for part in [buttons.upcast_ref::<gtk::Widget>(), more.upcast_ref()] {
                    let part_high = high(part, inner).min((height - y) / 2).max(0);
                    place(part, margin, y, inner, part_high);
                    y += if part_high > 0 { part_high + 8 } else { 0 };
                }
                return place(list, margin - 6, y, inner + 12, (height - y).max(1));
            }
            place(cover.upcast_ref(), 32, 16, side, side);
            let below = 16 + side + 18;
            let more_high = high(more.upcast_ref(), side).min(height - below).max(0);
            place(more.upcast_ref(), 32, below, side, more_high);
            let x = 32 + side + 28;
            let list_wide = width - x - 20;
            let mut y = 16;
            for (part, gap) in [(words, 16), (buttons, 14)] {
                let part_high = high(part.upcast_ref(), beside);
                place(part.upcast_ref(), x + 12, y, beside, part_high);
                y += part_high + gap;
            }
            place(list, x, y, list_wide, (height - y).max(1));
        }
    }

    fn place(child: &gtk::Widget, x: i32, y: i32, width: i32, height: i32) {
        // The stars leave the row of buttons only after the layout that has no room for them.
        let width = width.max(child.measure(gtk::Orientation::Horizontal, -1).0);
        child.measure(gtk::Orientation::Vertical, width);
        let place = graphene::Point::new(x as f32, y as f32);
        child.allocate(width.max(1), height, -1, Some(gsk::Transform::new().translate(&place)));
    }

    impl Detail {
        /// Class and lines of the title: as large as it fits.
        pub fn title_look(&self) -> (&'static str, i32) {
            title_look(self.title.label().chars().count(), self.beside.get(), self.narrow.get())
        }

        pub fn size_title(&self) {
            let (class, lines) = self.title_look();
            self.look.set((class, lines));
            self.title.set_css_classes(&[class]);
            self.title.set_lines(lines);
        }
    }
}

fn title_look(letters: usize, width: i32, narrow: bool) -> (&'static str, i32) {
    // A bold letter is a little wider than half its size, and lines do not end where the room does.
    let fits = |size: i32, lines: i32| letters as i32 * size * 56 / 100 <= width * lines * 85 / 100;
    match () {
        () if narrow => ("narrow-title", 2),
        () if fits(40, 2) => ("page-title", 2),
        () if fits(26, 2) => ("long-title", 2),
        () => ("long-title", 3),
    }
}

glib::wrapper! {
    pub struct Detail(ObjectSubclass<imp::Detail>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Detail {
    /// `more` stands under the cover.
    pub fn new(
        context: &Rc<Context>,
        buttons: &[&gtk::Widget],
        more: &impl IsA<gtk::Widget>,
        list: &impl IsA<gtk::Widget>,
    ) -> Self {
        let detail: Self = glib::Object::new();
        let imp = detail.imp();
        let cover = CoverView::new(&context.pictures, Picture::Page).lifted();
        let title = &imp.title;
        title.set_xalign(0.0);
        title.set_wrap(true);
        title.set_wrap_mode(pango::WrapMode::WordChar);
        title.set_ellipsize(pango::EllipsizeMode::End);
        title.set_accessible_role(gtk::AccessibleRole::Heading);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        words.append(title);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        for button in buttons {
            row.append(*button);
        }
        let more = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(more)
            .build();
        for child in [
            cover.upcast_ref::<gtk::Widget>(),
            words.upcast_ref(),
            row.upcast_ref(),
            more.upcast_ref(),
            list.upcast_ref(),
        ] {
            child.set_parent(&detail);
        }
        let shown = detail.downgrade();
        menu::attach(&cover, context, move |_, _| Some((shown.upgrade()?.thing()?, None)));
        let shown = detail.downgrade();
        drag::source(&cover, context, move || drag::Load::of(vec![shown.upgrade()?.thing()?]));
        let _ = imp.cover.set(cover);
        let _ = imp.words.set(words);
        let _ = imp.buttons.set(row);
        let _ = imp.more.set(more);
        let _ = imp.list.set(list.clone().upcast());
        detail
    }

    /// Facts stand under the cover, and below the songs in a narrow page. The stars end the row of buttons, and stand
    /// under `summary` there.
    pub fn follow_width(&self, facts: &Rc<Facts>, list: &List, stars: Option<(&Stars, &gtk::Label)>) {
        let (scroller, facts, list) = (self.imp().more.get().cloned(), facts.widget.clone(), list.clone());
        let places = self.imp().words.get().cloned().zip(self.imp().buttons.get().cloned());
        let buttons = self.imp().buttons.get().cloned();
        let stars = stars.map(|(stars, summary)| (stars.widget.clone(), summary.clone())).zip(places);
        let turned = move |narrow: bool| {
            if let Some(((stars, summary), (words, buttons))) = &stars {
                move_stars(stars, narrow, summary, words, buttons);
            }
            let Some(scroller) = &scroller else { return };
            let focus = take_focus(facts.upcast_ref());
            if narrow {
                scroller.set_child(gtk::Widget::NONE);
                facts.set_margin_top(18);
                facts.set_margin_bottom(18);
                list.set_foot(Some(facts.upcast_ref()));
            } else {
                list.set_foot(None);
                facts.set_margin_top(0);
                facts.set_margin_bottom(0);
                scroller.set_child(Some(&facts));
            }
            if let Some(focus) = focus {
                let buttons = buttons.clone();
                glib::idle_add_local_once(move || {
                    // Below a long list they are out of sight.
                    if !focus.is_mapped() || !focus.grab_focus() {
                        _ = buttons
                            .as_ref()
                            .map(|buttons| buttons.child_focus(gtk::DirectionType::TabForward));
                    }
                });
            }
        };
        let _ = self.imp().turned.set(Box::new(turned));
    }

    /// Below the title.
    pub fn add_words(&self, widget: &impl IsA<gtk::Widget>) {
        _ = self.imp().words.get().map(|words| words.append(widget));
    }

    fn thing(&self) -> Option<Thing> {
        self.imp().thing.borrow().clone()
    }

    pub fn show(&self, thing: &Thing) {
        let imp = self.imp();
        imp.thing.replace(Some(thing.clone()));
        let cover = self.cover();
        cover.set_shape(thing, false);
        cover.show(thing.cover(), thing.symbol());
        imp.title.set_label(thing.title());
        imp.size_title();
    }

    #[expect(clippy::expect_used, reason = "set in new, before anything else can call this")]
    pub fn cover(&self) -> &CoverView {
        self.imp().cover.get().expect("made in new")
    }
}

/// What in it has the focus, before it moves. The window would look for another one, so it has none meanwhile.
fn take_focus(moves: &gtk::Widget) -> Option<gtk::Widget> {
    let root = moves.root()?;
    let focus = root.focus().filter(|focus| focus.is_ancestor(moves))?;
    root.set_focus(gtk::Widget::NONE);
    Some(focus)
}

fn move_stars(stars: &gtk::Box, narrow: bool, summary: &gtk::Label, words: &gtk::Box, buttons: &gtk::Box) {
    let focus = take_focus(stars.upcast_ref());
    stars.unparent();
    if narrow {
        stars.add_css_class("below");
        stars.set_halign(gtk::Align::Start);
        words.insert_child_after(stars, Some(summary));
    } else {
        stars.remove_css_class("below");
        stars.set_halign(gtk::Align::Fill);
        buttons.append(stars);
    }
    _ = focus.map(|focus| focus.grab_focus());
}

#[cfg(test)]
mod tests {
    use super::title_look;

    #[test]
    fn a_title_is_as_large_as_it_fits() {
        assert_eq!(title_look(15, 500, false), ("page-title", 2));
        assert_eq!(title_look(45, 500, false), ("long-title", 2));
        assert_eq!(title_look(90, 500, false), ("long-title", 3));
        assert_eq!(title_look(15, 160, false), ("long-title", 2));
        assert_eq!(title_look(15, 200, true), ("narrow-title", 2));
    }
}
