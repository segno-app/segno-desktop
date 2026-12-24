//! Tiles under headings, thousands of them. `GtkGridView` has no headings, so this is a `GtkListView` whose rows are a
//! heading or a row of tiles. GTK keeps over a hundred rows ready around the view, which is too much to make and to lay
//! out in one frame. So only the rows near the view have tiles. The others are as high as if they had.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
};

use gtk::{gdk, gio, glib, graphene, prelude::*, subclass::prelude::*};

use super::{
    list::{reach_by_tab, sync},
    tile::{Look, Tile},
    tiles::{Shape, Tiles},
};
use crate::{context::Context, pages, thing::Thing};

/// Things under one heading, or under none.
pub type Group = (Option<String>, Vec<Thing>);

/// The distances of the design.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub look: Look,
    pub shape: Shape,
    /// The same in a narrow window.
    pub narrow: Shape,
    pub above_heading: i32,
    pub below_heading: i32,
    pub top: i32,
}

#[derive(Debug, Clone, PartialEq)]
enum Row {
    /// What stands above all groups.
    Head,
    Heading {
        text: String,
        first: bool,
    },
    Tiles {
        things: Vec<Thing>,
        last: bool,
        first: bool,
    },
}

/// How often rows are filled in one frame. Each time they need another layout.
const MOST_FILLS: u32 = 2;

mod imp {
    use super::*;

    /// One row of the list. It is used again for another one.
    #[derive(Default)]
    pub struct RowView {
        pub heading: gtk::Label,
        pub tiles: OnceCell<Tiles>,
        pub used: RefCell<Vec<Tile>>,
        pub things: RefCell<Vec<Thing>>,
        /// Whether the tiles show the things.
        pub is_current: Cell<bool>,
        pub item: glib::WeakRef<gtk::ListItem>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for RowView {
        const NAME: &'static str = "SegnoGridRow";
        type Type = super::RowView;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for RowView {
        fn constructed(&self) {
            self.parent_constructed();
            self.heading.add_css_class("index");
            self.heading.set_xalign(0.0);
            self.heading.set_height_request(28);
            self.obj().append(&self.heading);
        }
    }
    impl WidgetImpl for RowView {}
    impl BoxImpl for RowView {}
}

glib::wrapper! {
    pub struct RowView(ObjectSubclass<imp::RowView>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl RowView {
    /// Asked each time, because rows move without being bound again.
    fn position(&self) -> Option<u32> {
        let position = self.imp().item.upgrade()?.position();
        (position != gtk::INVALID_LIST_POSITION).then_some(position)
    }

    fn tile_of(&self, wanted: &Thing) -> Option<Tile> {
        let shows = |tile: &&Tile| tile.thing().is_some_and(|thing| thing.is_same(wanted));
        self.imp().used.borrow().iter().find(shows).cloned()
    }

    fn show(&self, grid: &Grid, row: &Row) {
        let imp = self.imp();
        let margin = pages::margin(&grid.widget, grid.width());
        self.set_margin_start(margin);
        self.set_margin_end(margin);
        let (style, shape) = (&grid.style, grid.shape());
        let tiles = imp.tiles.get_or_init(|| {
            let tiles = Tiles::new(shape);
            tiles.keep_height(&grid.taller);
            self.append(&tiles);
            tiles
        });
        let is_heading = matches!(row, Row::Heading { .. });
        imp.heading.set_visible(is_heading);
        tiles.set_visible(matches!(row, Row::Tiles { .. }));
        match row {
            Row::Head => {
                self.set_margin_top(style.top);
                self.set_margin_bottom(24);
                imp.things.take();
                imp.is_current.set(false);
                if let Some(head) = &*grid.head.borrow() {
                    // Taken out it would lose the focus.
                    if head.parent().as_ref() != Some(self.upcast_ref()) {
                        take(head);
                        self.append(head);
                    }
                }
            }
            Row::Heading { text, first } => {
                imp.heading.set_label(text);
                self.set_margin_top(if *first { style.top } else { style.above_heading });
                self.set_margin_bottom(style.below_heading);
            }
            Row::Tiles { things, last, first } => {
                tiles.set_shape(Shape { columns: grid.columns.get(), ..shape });
                self.set_margin_top(if *first { style.top } else { 0 });
                self.set_margin_bottom(if *last { 24 } else { shape.row_gap });
                imp.things.replace(things.clone());
                imp.is_current.set(false);
            }
        }
        grid.moved.set(true);
    }

    /// Gives it the tiles for what it shows.
    fn fill(&self, grid: &Grid) {
        let imp = self.imp();
        let Some(tiles) = imp.tiles.get() else { return };
        if imp.is_current.replace(true) {
            return;
        }
        let things = imp.things.borrow();
        let mut used = imp.used.borrow_mut();
        while used.len() < things.len() {
            let spare = grid.spare.borrow_mut().pop();
            let tile = spare.unwrap_or_else(|| grid.make_tile());
            tiles.append(&tile);
            used.push(tile);
        }
        while used.len() > things.len() {
            used.pop().inspect(|tile| grid.put_aside(tile));
        }
        for (tile, thing) in used.iter().zip(&*things) {
            tile.set(thing);
        }
    }

    fn empty(&self, grid: &Grid) {
        self.imp().is_current.set(false);
        for tile in self.imp().used.take() {
            grid.put_aside(&tile);
        }
    }
}

pub struct Grid {
    pub widget: gtk::ScrolledWindow,
    context: Rc<Context>,
    style: Style,
    list: gtk::ListView,
    store: gio::ListStore,
    head: RefCell<Option<gtk::Widget>>,
    groups: RefCell<Vec<Group>>,
    columns: Cell<usize>,
    margin: Cell<i32>,
    taller: Rc<Cell<i32>>,
    /// Tiles that no row needs now.
    spare: RefCell<Vec<Tile>>,
    /// Other rows can be near the view since the last layout.
    moved: Cell<bool>,
    /// What was at the top before the width began to change, and how far down.
    top: RefCell<Option<(Thing, f32)>>,
    /// What had the focus then, if it was in view.
    focused: RefCell<Option<Thing>>,
    /// The frames since the last change of the width.
    settled: Cell<u32>,
    /// It goes back to that place soon.
    returns: Cell<bool>,
    /// The last frame in which rows were filled, and how often.
    fills: Cell<(i64, u32)>,
    rows: RefCell<Vec<glib::WeakRef<RowView>>>,
}

impl Grid {
    pub fn new(context: &Rc<Context>, style: Style) -> Rc<Self> {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let grid = Rc::new_cyclic(|grid: &Weak<Self>| {
            let factory = gtk::SignalListItemFactory::new();
            let made = grid.clone();
            factory.connect_setup(move |_, item| {
                let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
                let row = glib::Object::builder::<RowView>()
                    .property("orientation", gtk::Orientation::Vertical)
                    .build();
                // The tiles are what is reached, not the row.
                item.set_focusable(false);
                item.set_activatable(false);
                item.set_selectable(false);
                row.imp().item.set(Some(item));
                item.set_child(Some(&row));
                if let Some(grid) = made.upgrade() {
                    let mut rows = grid.rows.borrow_mut();
                    rows.retain(|row| row.upgrade().is_some());
                    rows.push(row.downgrade());
                }
            });
            let bound = grid.clone();
            factory.connect_bind(move |_, item| {
                let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
                let row = item.item().and_downcast::<glib::BoxedAnyObject>();
                let view = item.child().and_downcast::<RowView>();
                if let (Some(grid), Some(row), Some(view)) = (bound.upgrade(), row, view) {
                    view.show(&grid, &row.borrow::<Row>());
                }
            });
            let unbound = grid.clone();
            factory.connect_unbind(move |_, item| {
                // The row is used for something else next.
                let view = item.downcast_ref::<gtk::ListItem>().and_then(gtk::ListItem::child);
                let head = unbound.upgrade().and_then(|grid| grid.head.borrow().clone());
                head.filter(|head| view.is_some() && head.parent() == view).inspect(take);
            });
            let list = gtk::ListView::new(Some(gtk::NoSelection::new(Some(store.clone()))), Some(factory));
            list.add_css_class("plain");
            let widget = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&list)
                .build();
            Self {
                widget,
                context: context.clone(),
                style,
                list,
                store,
                head: RefCell::default(),
                groups: RefCell::default(),
                columns: Cell::new(0),
                margin: Cell::new(0),
                taller: Rc::new(Cell::new(48)),
                spare: RefCell::default(),
                moved: Cell::new(false),
                fills: Cell::default(),
                top: RefCell::default(),
                focused: RefCell::default(),
                settled: Cell::new(0),
                returns: Cell::new(false),
                rows: RefCell::default(),
            }
        });
        grid.follow_view();
        let resized = Rc::downgrade(&grid);
        grid.widget.hadjustment().connect_page_size_notify(move |_| {
            // The list keeps a row in its place, also while what stands above it gets higher.
            let Some(grid) = resized.upgrade() else { return };
            // New rows start at the top, until it goes back to its place.
            let returns = grid.returns.get() && grid.top.borrow().is_some();
            let at_top = !returns && grid.widget.vadjustment().value() <= 0.0;
            if at_top {
                grid.top.take();
            } else {
                grid.keep_place();
            }
            // Not in the middle of a layout, and again after the others have followed the width.
            for priority in [glib::Priority::HIGH_IDLE, glib::Priority::LOW] {
                let resized = resized.clone();
                glib::idle_add_local_full(priority, move || {
                    // While a breakpoint changes it is hidden, and gets a width that does not stay.
                    if let Some(grid) = resized.upgrade().filter(|grid| grid.widget.is_mapped()) {
                        grid.fit();
                        if at_top {
                            grid.to_top();
                        }
                    }
                    glib::ControlFlow::Break
                });
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let pressed = Rc::downgrade(&grid);
        keys.connect_key_pressed(move |_, key, _, held| {
            let to = match key {
                gdk::Key::Down | gdk::Key::KP_Down => gtk::DirectionType::Down,
                gdk::Key::Up | gdk::Key::KP_Up => gtk::DirectionType::Up,
                gdk::Key::Left | gdk::Key::KP_Left => gtk::DirectionType::Left,
                gdk::Key::Right | gdk::Key::KP_Right => gtk::DirectionType::Right,
                _ => return glib::Propagation::Proceed,
            };
            let moved = held.is_empty() && pressed.upgrade().is_some_and(|grid| grid.move_focus(to));
            if moved { glib::Propagation::Stop } else { glib::Propagation::Proceed }
        });
        grid.list.add_controller(keys);
        let reached = Rc::downgrade(&grid);
        reach_by_tab(&grid.list, &grid.widget, move || {
            let grid = reached.upgrade();
            grid.and_then(|grid| grid.first_row_in_view()).inspect(|tile| _ = tile.grab_focus());
        });
        grid
    }

    /// Fills rows right after GTK has laid them out, in the same frame, so that no empty one is ever seen.
    fn follow_view(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.widget.vadjustment().connect_value_changed(move |_| {
            weak.upgrade().inspect(|grid| grid.moved.set(true));
        });
        let weak = Rc::downgrade(self);
        self.widget.vadjustment().connect_changed(move |_| {
            weak.upgrade().inspect(|grid| grid.moved.set(true));
        });
        let following = Rc::new(RefCell::new(None));
        let (weak, follows) = (Rc::downgrade(self), following.clone());
        self.widget.connect_map(move |widget| {
            let Some(clock) = widget.frame_clock() else { return };
            weak.upgrade().inspect(|grid| grid.moved.set(true));
            let hidden = weak.clone();
            // Its width may have changed meanwhile.
            glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
                hidden.upgrade().inspect(|grid| grid.fit());
                glib::ControlFlow::Break
            });
            let grid = weak.clone();
            let handler = clock.connect_layout(move |clock| {
                let Some(grid) = grid.upgrade().filter(|grid| grid.moved.get()) else { return };
                let (frame, fills) = grid.fills.get();
                let fills = if frame == clock.frame_counter() { fills } else { 0 };
                if fills == MOST_FILLS {
                    // GTK gives up on the fourth layout of a frame, and may draw it unfinished.
                    let clock = clock.clone();
                    glib::idle_add_local_once(move || clock.request_phase(gdk::FrameClockPhase::LAYOUT));
                    return;
                }
                grid.fills.set((clock.frame_counter(), fills + 1));
                grid.moved.set(false);
                grid.fill_near();
            });
            follows.replace(Some((clock, handler)));
        });
        self.widget.connect_unmap(move |_| {
            if let Some((clock, handler)) = following.take() {
                clock.disconnect(handler);
            }
        });
    }

    /// Tiles for the rows in view and for as many above and below.
    fn fill_near(&self) {
        let page = self.widget.vadjustment().page_size() as f32;
        let views: Vec<_> = self.rows.borrow().iter().filter_map(glib::WeakRef::upgrade).collect();
        // GTK gives a place only to rows in view. The others say something wrong.
        let in_view = |view: &&RowView| {
            let top = view.compute_point(&self.widget, &graphene::Point::zero()).filter(|_| view.is_mapped());
            top.is_some_and(|top| top.y() < page && top.y() + view.height() as f32 > 0.0)
        };
        let shown = || views.iter().filter(in_view).filter_map(RowView::position);
        let Some((first, last)) = shown().min().zip(shown().max()) else { return };
        let more = last - first + 1;
        let near = first.saturating_sub(more)..=last.saturating_add(more);
        let is_near = |view: &&RowView| {
            !view.imp().heading.is_visible()
                && view.position().is_some_and(|position| near.contains(&position))
        };
        let (near, far): (Vec<_>, Vec<_>) = views.iter().partition(is_near);
        far.iter().filter(|view| view.focus_child().is_none()).for_each(|view| view.empty(self));
        near.iter().for_each(|view| view.fill(self));
    }

    fn put_aside(&self, tile: &Tile) {
        tile.unparent();
        self.spare.borrow_mut().push(tile.clone());
    }

    fn width(&self) -> i32 {
        self.widget.hadjustment().page_size() as i32
    }

    fn make_tile(&self) -> Tile {
        let tile = Tile::new(&self.context, self.style.look);
        tile.make_one_of_many();
        tile
    }

    fn shape(&self) -> Shape {
        if pages::is_narrow(&self.widget, self.width()) { self.style.narrow } else { self.style.shape }
    }

    /// The tiles beside each other, for the width there is now.
    fn fit(&self) {
        let width = self.width();
        if width <= 1 {
            return;
        }
        let margin = pages::margin(&self.widget, width);
        let columns = self.shape().columns_in(width - 2 * margin);
        let was = self.columns.replace(columns);
        let columns_changed = was != columns;
        if was == 0 {
            // Rows without tiles need a height before the first one has been laid out.
            let tile = self.make_tile();
            let (side, _) = self.shape().fit(width - 2 * margin);
            self.taller.set(tile.measure(gtk::Orientation::Vertical, side).1 - side);
            self.put_aside(&tile);
        }
        if self.margin.replace(margin) != margin || columns_changed {
            let focus = self.widget.root().and_then(|root| root.focus()).and_downcast::<Tile>();
            let focus = focus.filter(|tile| tile.is_ancestor(&self.list)).and_then(|tile| tile.spot());
            self.fill();
            // Rows that stay the same have other margins now.
            for view in self.rows.borrow().iter().filter_map(glib::WeakRef::upgrade) {
                if let Some(row) = view.position().and_then(|position| self.row(position)) {
                    view.show(self, &row.borrow::<Row>());
                }
            }
            if let Some(spot) = focus {
                Rc::new(spot).focus_soon(self.list.upcast_ref(), || {});
            }
            self.bring_top();
        }
    }

    /// The list only brings a row into view, and other rows are above it after a change of columns.
    fn keep_place(self: &Rc<Self>) {
        self.settled.set(0);
        // One change of the window can bring several widths. The place is gone when the focus or the top took over.
        if self.returns.get() && self.top.borrow().is_some() {
            return;
        }
        // Until someone scrolls it stays the same one. The first of its row would go further up with each change.
        if self.moved_by().is_none_or(|by| by.abs() > 2.0) {
            let first = self.first_row_in_view();
            self.top.replace(first.and_then(|tile| Some((tile.thing()?, self.height_of(&tile)?))));
        }
        if self.top.borrow().is_none() {
            return;
        }
        // The window looks for another focus with each change of columns, so only the first one counts.
        if self.returns.replace(true) {
            return;
        }
        let focus = self.widget.root().and_then(|root| root.focus()).and_downcast::<Tile>();
        let focus = focus.filter(|tile| tile.is_ancestor(&self.list) && self.is_in_view(tile));
        self.focused.replace(focus.and_then(|tile| tile.thing()));
        let weak = Rc::downgrade(self);
        self.widget.add_tick_callback(move |_, _| {
            let Some(grid) = weak.upgrade() else { return glib::ControlFlow::Break };
            grid.settled.set(grid.settled.get() + 1);
            if grid.settled.get() < 3 {
                return glib::ControlFlow::Continue;
            }
            let place = grid.widget.vadjustment();
            match grid.moved_by() {
                Some(by) if by.abs() > 2.0 => place.set_value(place.value() + f64::from(by)),
                Some(_) => {}
                // It was hidden, or another width came in between.
                None => grid.bring_top(),
            }
            if grid.settled.get() == 6 {
                grid.bring_focused();
            }
            // The tiles may still follow the last width.
            if grid.settled.get() < 10 {
                return glib::ControlFlow::Continue;
            }
            grid.returns.set(false);
            if let Some(focused) = grid.focused.take() {
                let tile = grid.views().iter().find_map(|view| view.tile_of(&focused));
                tile.filter(|tile| !tile.has_focus()).inspect(|tile| _ = tile.grab_focus());
            }
            glib::ControlFlow::Break
        });
    }

    /// The focus counts for more than the place at the top.
    fn bring_focused(&self) {
        let Some(focused) = self.focused.borrow().clone() else { return };
        let page = self.widget.vadjustment().page_size() as f32;
        let row = self.views().into_iter().find(|view| view.tile_of(&focused).is_some());
        let is_whole = row.is_some_and(|row| {
            self.height_of(&row).is_some_and(|top| top >= 0.0 && top + row.height() as f32 <= page)
        });
        if is_whole {
            return;
        }
        if let Some(position) = self.position_of(&focused) {
            self.top.take();
            self.list.scroll_to(position, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn is_in_view(&self, widget: &impl IsA<gtk::Widget>) -> bool {
        let page = self.widget.vadjustment().page_size() as f32;
        self.height_of(widget).is_some_and(|top| top < page && top + widget.as_ref().height() as f32 > 0.0)
    }

    fn bring_top(&self) {
        let position = self.top.borrow().as_ref().and_then(|(top, _)| self.position_of(top));
        if let Some(position) = position.filter(|&position| position > 0) {
            self.list.scroll_to(position, gtk::ListScrollFlags::NONE, None);
        }
    }

    /// How far what was at the top is from its place, if it is in view.
    fn moved_by(&self) -> Option<f32> {
        let top = self.top.borrow();
        let (top, was) = top.as_ref()?;
        let row = self.views().into_iter().find(|view| view.tile_of(top).is_some())?;
        Some(self.height_of(&row)? - was)
    }

    /// How far below the top edge it is.
    fn height_of(&self, widget: &impl IsA<gtk::Widget>) -> Option<f32> {
        widget.compute_point(&self.widget, &graphene::Point::zero()).map(|point| point.y())
    }

    /// Above all groups, and it scrolls with them. It is there from the next `show` on.
    pub fn set_head(&self, head: Option<&gtk::Widget>) {
        if *self.head.borrow() != head.cloned() {
            self.head.replace(head.cloned()).inspect(take);
        }
    }

    pub fn show(&self, groups: Vec<Group>) {
        self.groups.replace(groups);
        if self.columns.get() == 0 {
            // It shows with the first layout.
            return self.fit();
        }
        self.fill();
    }

    /// For a head that came after the rest. Who is at the top sees it.
    pub fn refill(&self) {
        if self.groups.borrow().is_empty() || self.columns.get() == 0 {
            return;
        }
        let at_top = self.widget.vadjustment().value() <= 0.0;
        self.fill();
        if at_top {
            self.to_top();
        }
    }

    /// Also right after `show`: the list keeps its place among the new rows if only the scroll bar is moved.
    pub fn to_top(&self) {
        // Nothing takes it back to the place from before a change of the width.
        self.top.take();
        self.focused.take();
        if self.store.n_items() > 0 {
            self.list.scroll_to(0, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn fill(&self) {
        let mut rows = Vec::new();
        rows.extend(self.head.borrow().is_some().then_some(Row::Head));
        for (heading, things) in &*self.groups.borrow() {
            if let Some(text) = heading {
                rows.push(Row::Heading { text: text.clone(), first: rows.is_empty() });
            }
            let count = things.len().div_ceil(self.columns.get().max(1));
            for (index, things) in things.chunks(self.columns.get().max(1)).enumerate() {
                let (last, first) = (index + 1 == count, rows.is_empty());
                rows.push(Row::Tiles { things: things.to_vec(), last, first });
            }
        }
        sync(&self.store, rows);
    }

    fn row(&self, position: u32) -> Option<glib::BoxedAnyObject> {
        self.store.item(position).and_downcast()
    }

    fn position_of(&self, wanted: &Thing) -> Option<u32> {
        (0..self.store.n_items()).find(|&position| {
            self.row(position).is_some_and(|row| match &*row.borrow::<Row>() {
                Row::Tiles { things, .. } => things.iter().any(|thing| thing.is_same(wanted)),
                Row::Head | Row::Heading { .. } => false,
            })
        })
    }

    fn views(&self) -> Vec<RowView> {
        self.rows.borrow().iter().filter_map(glib::WeakRef::upgrade).filter(WidgetExt::is_mapped).collect()
    }

    fn first_row_in_view(&self) -> Option<Tile> {
        let shown = self.views().into_iter().filter_map(|view| Some((self.height_of(&view)?, view)));
        let shown = shown.filter(|(y, view)| *y >= 0.0 && !view.imp().used.borrow().is_empty());
        let (_, first) = shown.min_by(|(one, _), (other, _)| one.total_cmp(other))?;
        first.imp().used.borrow().first().cloned()
    }

    /// To the tile above or below, also in a row that is not in view yet. What stands above the rows moves it itself.
    fn move_focus(self: &Rc<Self>, direction: gtk::DirectionType) -> bool {
        use gtk::DirectionType::{Down, Up};
        let Some(focus) = self.widget.root().and_then(|root| root.focus()) else { return false };
        let head = self.head.borrow().clone();
        if let Some(head) = head.filter(|head| focus.is_ancestor(head)) {
            return match direction {
                _ if head.child_focus(direction) => true,
                Down => self.focus_from(0, 0, true),
                Up => false,
                // At an end the list would take it for itself.
                _ => true,
            };
        }
        let Ok(tile) = focus.downcast::<Tile>() else { return false };
        if !matches!(direction, Down | Up) {
            _ = tile.parent().map(|row| row.child_focus(direction));
            return true;
        }
        let views = self.views();
        let place = views.iter().find_map(|view| {
            let column = view.imp().used.borrow().iter().position(|used| *used == tile)?;
            Some((view.position()?, column))
        });
        place.is_some_and(|(from, column)| self.focus_from(from, column, direction == Down))
    }

    /// To the next row of tiles after or before `from`, or to what stands above them all.
    fn focus_from(self: &Rc<Self>, from: u32, column: usize, down: bool) -> bool {
        let mut to = from;
        loop {
            let next = if down { to.checked_add(1) } else { to.checked_sub(1) };
            let Some(row) = next.and_then(|next| self.row(next)) else { return false };
            to = next.unwrap_or(to);
            if matches!(&*row.borrow::<Row>(), Row::Tiles { .. } | Row::Head) {
                break;
            }
        }
        self.list.scroll_to(to, gtk::ListScrollFlags::NONE, None);
        let grid = Rc::downgrade(self);
        let focus = move || {
            let Some(grid) = grid.upgrade() else { return };
            let view = grid.views().into_iter().find(|view| view.position() == Some(to));
            let Some(view) = view.filter(|view| !view.imp().heading.is_visible()) else { return };
            if let Some(head) = grid.head.borrow().as_ref().filter(|head| head.is_ancestor(&view)) {
                _ = head.child_focus(gtk::DirectionType::Up);
                return;
            }
            view.fill(&grid);
            let used = view.imp().used.borrow().clone();
            used.get(column).or(used.last()).inspect(|tile| _ = tile.grab_focus());
        };
        glib::idle_add_local_once(focus);
        true
    }
}

/// Out of the row it stands in.
fn take(head: &gtk::Widget) {
    if let Some(row) = head.parent().and_downcast::<gtk::Box>() {
        row.remove(head);
    }
}
