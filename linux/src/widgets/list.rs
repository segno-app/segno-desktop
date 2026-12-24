//! Rows of songs or albums under headings: number or cover, title, second line, length.

use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};

use gtk::{gio, glib, pango, prelude::*, subclass::prelude::*};

use super::{ahead, marked::MarkedCover, tile::return_sign};
use crate::{
    context::Context,
    drag, menu,
    playing::Playing,
    state::{About, State},
    thing::Thing,
    words,
};

/// Changes only what differs, so that the other rows keep selection and focus (REQ-BRW-10).
/// Says whether anything did.
pub fn sync<T: PartialEq + 'static>(store: &gio::ListStore, new: Vec<T>) -> bool {
    let same = |position: u32, new: &T| {
        let old = store.item(position).and_downcast::<glib::BoxedAnyObject>();
        old.is_some_and(|old| *old.borrow::<T>() == *new)
    };
    let old = store.n_items();
    let count = new.len() as u32;
    let start = (0..old.min(count)).take_while(|&at| same(at, &new[at as usize])).count() as u32;
    let most = old.min(count) - start;
    let end = (1..=most).take_while(|&back| same(old - back, &new[(count - back) as usize])).count() as u32;
    let changed = new.into_iter().skip(start as usize).take((count - start - end) as usize);
    let changed: Vec<_> = changed.map(glib::BoxedAnyObject::new).collect();
    let is_other = old != start + end || !changed.is_empty();
    if is_other {
        store.splice(start, old - start - end, &changed);
    }
    is_other
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lead {
    /// "–" when the song has none.
    Number(Option<u32>),
    Cover(i32),
    /// An album in a discography.
    Year(Option<i32>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Heading {
        text: String,
        note: String,
        large: bool,
    },
    Thing {
        thing: Thing,
        lead: Lead,
        subtitle: String,
        note: String,
        /// The song an album was left in. Its note says where.
        stopped: bool,
        /// Its place in what a double click plays.
        index: usize,
        height: i32,
    },
    /// What the page has below its songs.
    Foot,
}

impl Line {
    pub fn height(&self) -> i32 {
        match self {
            Self::Heading { large: true, .. } => 40,
            Self::Heading { .. } => 32,
            Self::Thing { height, .. } => *height,
            Self::Foot => -1,
        }
    }

    /// What a screen reader says for it. `at` is the place of a paused song. `is_best`: Return opens it.
    fn spoken(&self, at: Option<&str>, is_best: bool) -> String {
        let key = if is_best { words::OPENS_WITH_RETURN } else { "" };
        let words = match self {
            Self::Heading { text, note, .. } => vec![text.as_str(), note],
            Self::Thing { thing, subtitle, note, .. } => {
                vec![thing.title(), key, subtitle, at.unwrap_or(note)]
            }
            Self::Foot => Vec::new(),
        };
        words.into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

/// What Play does with a line.
type Play = Rc<dyn Fn(&Line)>;
/// The songs that are selected in the list.
type Selected = Rc<dyn Fn() -> Vec<Thing>>;
/// The one widget that stands below the songs.
type Foot = Rc<RefCell<Option<gtk::Widget>>>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LineView {
        pub context: OnceCell<Rc<Context>>,
        pub line: RefCell<Option<Line>>,
        /// The place in the list, which has the words for a screen reader.
        pub item: glib::WeakRef<gtk::ListItem>,
        /// The same in a `GtkListBox`. Told by who puts it there: asking a new `GtkListView` row for its parent frees it.
        pub row: glib::WeakRef<gtk::ListBoxRow>,
        pub play: OnceCell<Play>,
        pub selected: OnceCell<Selected>,
        pub lead: gtk::Stack,
        pub number: gtk::Label,
        pub year: gtk::Label,
        pub speaker: gtk::Image,
        pub cover: OnceCell<MarkedCover>,
        pub mark: gtk::Image,
        pub words: gtk::Box,
        pub title: gtk::Label,
        pub subtitle: gtk::Label,
        pub note: gtk::Label,
        /// The key that opens it, on the best match in Search.
        pub key: RefCell<Option<adw::ShortcutLabel>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LineView {
        const NAME: &'static str = "SegnoLine";
        type Type = super::LineView;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for LineView {}
    impl WidgetImpl for LineView {}
    impl BoxImpl for LineView {}
}

glib::wrapper! {
    pub struct LineView(ObjectSubclass<imp::LineView>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

/// The row that shows `thing`, if it is in sight.
fn row_of(view: &gtk::ListView, thing: &Thing) -> Option<LineView> {
    let rows = std::iter::successors(view.first_child(), gtk::Widget::next_sibling);
    let mut rows = rows.filter_map(|row| row.first_child().and_downcast::<LineView>());
    rows.find(|row| {
        let line = row.imp().line.borrow();
        row.is_mapped() && matches!(&*line, Some(Line::Thing { thing: own, .. }) if own.is_same(thing))
    })
}

impl LineView {
    fn cover(&self) -> Option<&MarkedCover> {
        self.imp().cover.get()
    }

    /// What ▶ does: a song plays as in the menu.
    fn plays(&self) -> impl Fn() + 'static {
        let view = self.downgrade();
        move || {
            let Some(view) = view.upgrade() else { return };
            match (view.line(), view.imp().play.get(), view.imp().context.get()) {
                (Some(line @ Line::Thing { thing: Thing::Song(_), .. }), Some(play), _) => play(&line),
                (Some(Line::Thing { thing, .. }), _, Some(context)) => context.play(&thing),
                _ => {}
            }
        }
    }

    /// `play` is what Play in the menu does for a song.
    pub fn new(context: &Rc<Context>, play: Play) -> Self {
        let view: Self = glib::Object::builder().property("spacing", 12).build();
        let imp = view.imp();
        let _ = imp.context.set(context.clone());
        let _ = imp.play.set(play);
        let cover = MarkedCover::new(&context.pictures, 40, view.plays());
        imp.number.set_xalign(1.0);
        imp.year.set_xalign(0.0);
        imp.year.add_css_class("index");
        imp.lead.set_hhomogeneous(false);
        imp.lead.set_vhomogeneous(false);
        imp.lead.set_valign(gtk::Align::Center);
        imp.lead.add_named(&imp.number, Some("number"));
        imp.lead.add_named(&imp.speaker, Some("speaker"));
        view.append(&imp.lead);
        view.append(&imp.year);
        view.append(&cover.widget);
        let _ = imp.cover.set(cover);
        for label in [&imp.title, &imp.subtitle] {
            label.set_xalign(0.0);
            label.set_ellipsize(pango::EllipsizeMode::End);
        }
        imp.subtitle.set_css_classes(&["caption", "dim-label"]);
        let first = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        first.append(&imp.mark);
        first.append(&imp.title);
        let words = &imp.words;
        words.set_orientation(gtk::Orientation::Vertical);
        words.set_spacing(1);
        words.set_valign(gtk::Align::Center);
        words.set_hexpand(true);
        words.append(&first);
        words.append(&imp.subtitle);
        view.append(words);
        imp.note.add_css_class("numeric");
        view.append(&imp.note);
        for part in [imp.lead.upcast_ref::<gtk::Widget>(), imp.note.upcast_ref()] {
            part.set_valign(gtk::Align::Center);
        }

        let weak = view.downgrade();
        ahead::read(&view, &context.pictures, move || match weak.upgrade()?.line()? {
            Line::Thing { thing: Thing::Song(_), .. } | Line::Heading { .. } | Line::Foot => None,
            Line::Thing { thing, .. } => thing.cover().cloned(),
        });
        let weak = view.downgrade();
        menu::attach(&view, context, move |_, _| {
            let view = weak.upgrade()?;
            let line = view.imp().line.borrow().clone()?;
            let Line::Thing { thing, .. } = &line else { return None };
            let play = view.imp().play.get()?.clone();
            let thing = thing.clone();
            let own: Option<menu::Play> =
                matches!(thing, Thing::Song(_)).then(|| -> menu::Play { Rc::new(move || play(&line)) });
            Some((thing, own))
        });
        let weak = view.downgrade();
        drag::source(&view, context, move || {
            let view = weak.upgrade()?;
            let Some(Line::Thing { thing, .. }) = view.line() else { return None };
            // All that are selected, if this one is among them.
            let selected = view.imp().selected.get().map(|selected| selected()).unwrap_or_default();
            drag::Load::of(if selected.contains(&thing) { selected } else { vec![thing] })
        });
        context.state.on(About::Live, &view, |view, state| view.mark(state));
        context.state.on(About::Ratings, &view, |view, state| view.mark(state));
        view
    }

    pub fn show(&self, line: &Line) {
        let imp = self.imp();
        let Some(cover) = imp.cover.get() else { return };
        let title_class = match line {
            Line::Heading { large: true, .. } => "title-4",
            Line::Heading { .. } => "caption-heading",
            Line::Foot => "",
            Line::Thing { thing: Thing::Album(_), .. } => "heading",
            Line::Thing { .. } => "",
        };
        imp.title.set_css_classes(&[title_class]);
        self.set_height_request(line.height());
        // Text that wraps gets its height right only where it has the whole width.
        let is_foot = *line == Line::Foot;
        self.set_orientation(if is_foot { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal });
        for part in [imp.words.upcast_ref::<gtk::Widget>(), imp.note.upcast_ref()] {
            part.set_visible(!is_foot);
        }
        match line {
            Line::Foot => {
                for part in [
                    imp.lead.upcast_ref::<gtk::Widget>(),
                    imp.year.upcast_ref(),
                    cover.widget.upcast_ref(),
                    imp.subtitle.upcast_ref(),
                    imp.mark.upcast_ref(),
                ] {
                    part.set_visible(false);
                }
            }
            Line::Heading { text, note, large } => {
                for part in [
                    imp.lead.upcast_ref::<gtk::Widget>(),
                    imp.year.upcast_ref(),
                    cover.widget.upcast_ref(),
                    imp.subtitle.upcast_ref(),
                    imp.mark.upcast_ref(),
                ] {
                    part.set_visible(false);
                }
                if !large {
                    imp.title.add_css_class("dim-label");
                }
                imp.title.set_label(text);
                imp.note.set_label(note);
                imp.note.set_css_classes(if *large {
                    &["title-4", "dim-label"]
                } else {
                    &["caption", "dim-label", "numeric"]
                });
            }
            Line::Thing { thing, lead, subtitle, .. } => {
                imp.lead.set_visible(matches!(lead, Lead::Number(_)));
                imp.lead.set_width_request(22);
                imp.year.set_visible(matches!(lead, Lead::Year(_)));
                imp.year.set_width_request(44);
                cover.widget.set_visible(!matches!(lead, Lead::Number(_)));
                match lead {
                    Lead::Number(number) => {
                        imp.number.set_label(&number.map_or("–".into(), |number| number.to_string()))
                    }
                    Lead::Year(year) => {
                        imp.year.set_label(&year.map(|year| year.to_string()).unwrap_or_default())
                    }
                    Lead::Cover(_) => {}
                }
                imp.number.set_css_classes(&["dim-label", "numeric"]);
                let side = if let Lead::Cover(side) = lead { *side } else { 64 };
                if !matches!(lead, Lead::Number(_)) {
                    cover.set_side(side);
                    cover.set(thing);
                }
                imp.title.set_label(thing.title());
                imp.subtitle.set_visible(!subtitle.is_empty());
                imp.subtitle.set_label(subtitle);
            }
        }
        imp.line.replace(Some(line.clone()));
        if let Some(context) = imp.context.get() {
            self.mark(&context.state);
        }
    }

    /// A row for a `GtkListBox`.
    pub fn into_row(self) -> gtk::ListBoxRow {
        let row = gtk::ListBoxRow::builder().child(&self).build();
        self.imp().row.set(Some(&row));
        _ = self.imp().context.get().map(|context| self.mark(&context.state));
        row
    }

    /// Whether Return opens it.
    pub fn set_best(&self, is_best: bool) {
        let imp = self.imp();
        if let Some(row) = imp.row.upgrade() {
            if is_best { row.add_css_class("best") } else { row.remove_css_class("best") }
        }
        if is_best && imp.key.borrow().is_none() {
            let label = return_sign();
            self.insert_child_after(&label, Some(&imp.words));
            imp.key.replace(Some(label));
        } else if !is_best {
            _ = imp.key.take().map(|label| self.remove(&label));
        }
        _ = imp.context.get().map(|context| self.mark(&context.state));
    }

    /// Its page. That of a song is its album's.
    pub fn open(&self) {
        let imp = self.imp();
        if let (Some(Line::Thing { thing, .. }), Some(context), Some(cover)) =
            (self.line(), imp.context.get(), imp.cover.get())
        {
            context.open_from(&thing, &cover.cover);
        }
    }

    pub fn line(&self) -> Option<Line> {
        self.imp().line.borrow().clone()
    }

    fn mark(&self, state: &State) {
        let imp = self.imp();
        let line = imp.line.borrow();
        let Some(Line::Thing { thing, lead, note, stopped, .. }) = &*line else { return };
        let playing = thing.is_now(state).then(|| state.playing());
        let paused = match thing {
            Thing::Song(song) if playing.is_some() => {
                state.paused_at().map(|at| words::place_in(at, song.duration_ms))
            }
            _ => None,
        };
        imp.note.set_label(paused.as_deref().unwrap_or(note));
        let is_place = *stopped || paused.is_some();
        imp.note.set_css_classes(if is_place { &["numeric"] } else { &["dim-label", "numeric"] });
        // Instead of the number, on the cover, or before the title: the first that the row has.
        let (numbered, large) = (matches!(lead, Lead::Number(_)), matches!(lead, Lead::Year(_)));
        imp.lead.set_visible_child_name(if playing.is_some() { "speaker" } else { "number" });
        imp.mark.set_visible(playing.is_some() && !numbered && !large);
        if let Some(playing) = &playing {
            playing.show_in(&imp.speaker);
            playing.show_in(&imp.mark);
            for class in ["accent", "now"] {
                imp.title.add_css_class(class);
            }
        } else {
            for class in ["accent", "now"] {
                imp.title.remove_css_class(class);
            }
        }
        let mut words = vec![
            line.as_ref()
                .map(|line| line.spoken(paused.as_deref(), imp.key.borrow().is_some()))
                .unwrap_or_default(),
        ];
        if numbered {
            words.extend(playing.as_ref().map(Playing::words));
        } else {
            words.extend(imp.cover.get().map(|cover| cover.mark(state)).unwrap_or_default());
        }
        let words = words.join(", ");
        _ = imp.item.upgrade().map(|item| item.set_accessible_label(&words));
        let label = gtk::accessible::Property::Label(&words);
        _ = imp.row.upgrade().map(|row| row.update_property(&[label]));
    }
}

/// One stop for Tab, inside which the arrow keys move. GTK's own way in ends at the first row, and that can be a
/// heading, which takes no focus. Then the scroller has it, and `enter` finds the right row.
pub fn reach_by_tab(list: &gtk::ListView, scroller: &gtk::ScrolledWindow, enter: impl Fn() + 'static) {
    list.set_tab_behavior(gtk::ListTabBehavior::Item);
    let enter = Rc::new(enter);
    scroller.connect_has_focus_notify(move |scroller| {
        if scroller.has_focus() {
            let enter = enter.clone();
            glib::idle_add_local_once(move || enter());
        }
    });
}

/// A long list of such lines. `GtkListView` with one kind of row.
#[derive(Clone)]
pub struct List {
    pub widget: gtk::ScrolledWindow,
    store: gio::ListStore,
    foot: Foot,
}

impl List {
    /// `play` is what a double click, Enter and the menu's Play do with a song. A click on anything else opens it.
    pub fn new(context: &Rc<Context>, songs: bool, play: impl Fn(&Line) + 'static) -> Self {
        let play: Play = Rc::new(play);
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection: gtk::SelectionModel = if songs {
            gtk::MultiSelection::new(Some(store.clone())).upcast()
        } else {
            gtk::NoSelection::new(Some(store.clone())).upcast()
        };
        let chosen = selection.downgrade();
        let selected: Selected = Rc::new(move || {
            let Some(model) = chosen.upgrade() else { return Vec::new() };
            let rows = model.selection();
            let song = |nth| match &*model
                .item(rows.nth(nth))
                .and_downcast::<glib::BoxedAnyObject>()?
                .borrow::<Line>()
            {
                Line::Thing { thing, .. } => Some(thing.clone()),
                Line::Heading { .. } | Line::Foot => None,
            };
            (0..rows.size() as u32).filter_map(song).collect()
        });
        let factory = gtk::SignalListItemFactory::new();
        let (made, plays) = (context.clone(), play.clone());
        factory.connect_setup(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let view = LineView::new(&made, plays.clone());
            let _ = view.imp().selected.set(selected.clone());
            view.imp().item.set(Some(item));
            item.set_child(Some(&view));
        });
        let foot = Foot::default();
        let bound = foot.clone();
        factory.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let line = item.item().and_downcast::<glib::BoxedAnyObject>();
            if let (Some(line), Some(view)) = (line, item.child().and_downcast::<LineView>()) {
                let is_thing = matches!(&*line.borrow::<Line>(), Line::Thing { .. });
                item.set_selectable(is_thing && songs);
                item.set_activatable(is_thing);
                item.set_focusable(is_thing);
                item.set_accessible_label(&line.borrow::<Line>().spoken(None, false));
                view.show(&line.borrow::<Line>());
                if let (Line::Foot, Some(foot)) = (&*line.borrow::<Line>(), &*bound.borrow()) {
                    take(foot);
                    view.append(foot);
                }
            }
        });
        let bound = foot.clone();
        factory.connect_unbind(move |_, item| {
            // The row is used for something else next.
            let view = item.downcast_ref::<gtk::ListItem>().and_then(gtk::ListItem::child);
            let foot = bound.borrow().clone();
            foot.filter(|foot| view.is_some() && foot.parent() == view).inspect(take);
        });
        let view = gtk::ListView::new(Some(selection), Some(factory));
        view.add_css_class("lines");
        view.set_single_click_activate(!songs);
        let (rows, context) = (store.clone(), context.clone());
        view.connect_activate(move |view, position| {
            let Some(line) = rows.item(position).and_downcast::<glib::BoxedAnyObject>() else { return };
            let line = line.borrow::<Line>().clone();
            match &line {
                Line::Thing { thing: Thing::Song(_), .. } => play(&line),
                Line::Thing { thing, .. } => match row_of(view, thing) {
                    Some(row) => {
                        _ = row.cover().map(|cover| context.open_from(thing, &cover.cover));
                    }
                    None => _ = thing.page().inspect(|page| context.open(page)),
                },
                Line::Heading { .. } | Line::Foot => {}
            }
        });
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        let (rows, reached) = (store.clone(), view.downgrade());
        reach_by_tab(&view, &widget, move || {
            let is_thing = |&position: &u32| {
                let line = rows.item(position).and_downcast::<glib::BoxedAnyObject>();
                line.is_some_and(|line| matches!(&*line.borrow::<Line>(), Line::Thing { .. }))
            };
            if let (Some(view), Some(first)) = (reached.upgrade(), (0..rows.n_items()).find(is_thing)) {
                view.scroll_to(first, gtk::ListScrollFlags::FOCUS, None);
            }
        });
        Self { widget, store, foot }
    }

    pub fn show(&self, mut lines: Vec<Line>) {
        if self.foot.borrow().is_some() {
            lines.push(Line::Foot);
        }
        sync(&self.store, lines);
    }

    /// Below the last line, and it scrolls with them.
    pub fn set_foot(&self, foot: Option<&gtk::Widget>) {
        let had = self.foot.borrow().is_some();
        if had {
            self.store.remove(self.store.n_items() - 1);
            self.foot.take().inspect(take);
        }
        if let Some(foot) = foot {
            self.foot.replace(Some(foot.clone()));
            self.store.append(&glib::BoxedAnyObject::new(Line::Foot));
        }
    }
}

/// Out of the row it stands in.
fn take(foot: &gtk::Widget) {
    if let Some(row) = foot.parent().and_downcast::<gtk::Box>() {
        row.remove(foot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_differs_is_replaced() {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        sync(&store, vec![1, 2, 3, 4]);
        let object = |at| store.item(at).unwrap();
        let (first, last) = (object(0), object(3));
        let changes = Rc::new(RefCell::new(Vec::new()));
        let seen = changes.clone();
        store
            .connect_items_changed(move |_, at, removed, added| seen.borrow_mut().push((at, removed, added)));
        sync(&store, vec![1, 2, 3, 4]);
        assert!(changes.borrow().is_empty());
        sync(&store, vec![1, 9, 8, 3, 4]);
        assert_eq!(*changes.borrow(), [(1, 1, 2)]);
        assert!(first == object(0) && last == object(4));
        sync(&store, vec![4]);
        assert!(last == object(0));
        sync(&store, vec![4, 4, 4]);
        assert_eq!(store.n_items(), 3);
        sync::<i32>(&store, vec![]);
        assert_eq!(store.n_items(), 0);
    }
}
