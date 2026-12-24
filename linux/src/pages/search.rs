//! Artists, albums and songs while typing (REQ-BRW-06).

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    sync::Arc,
};

use adw::prelude::*;
use gtk::glib;
use segno_client::{
    api::Song,
    library::{Found, FoundKind, Library, ReadError},
};

use super::{Content, Frame, margin, playlist::song_line, read};
use crate::{
    context::Context,
    thing::Thing,
    widgets::{
        list::{Line, LineView},
        sides::Sides,
        tile::{Look, Tile},
        tiles::{Shape, Tiles},
    },
};

/// So many are read at once after Show All.
const STEP: usize = 100;
/// Show All keeps all it found, which can be thousands. So many of them have a picture that opens a page sharp.
const FIRST: usize = 20;
const KINDS: [FoundKind; 3] = [FoundKind::Artists, FoundKind::Albums, FoundKind::Songs];

const COLUMNS: Shape = Shape { target: 380, gap: 24, row_gap: 4, rows: 2, columns: 3 };
const COVER: i32 = 52;

pub struct Search {
    context: Rc<Context>,
    frame: Frame,
    text: RefCell<String>,
    artists: Part,
    albums: Part,
    songs: gtk::Box,
    songs_count: gtk::Label,
    songs_more: gtk::Button,
    song_rows: gtk::ListBox,
    /// The songs in the rows.
    listed: RefCell<Vec<Arc<Song>>>,
    scroller: gtk::ScrolledWindow,
    /// The kinds, as in `KINDS`, that Show All was pressed for.
    all: [Cell<bool>; 3],
    /// The next of them are on their way.
    comes: RefCell<Option<glib::JoinHandle<()>>>,
    /// The text whose answer is shown.
    shown: RefCell<String>,
    /// Enter was pressed before the answer came.
    opens: Cell<bool>,
    found: RefCell<Found>,
}

/// Tiles under a heading with their number.
struct Part {
    widget: gtk::Box,
    count: gtk::Label,
    more: gtk::Button,
    tiles: Tiles,
}

fn heading(title: &str) -> (gtk::Box, gtk::Label, gtk::Button) {
    let head = gtk::Box::builder().spacing(8).height_request(34).build();
    let label = gtk::Label::builder().label(title).css_classes(["title-4"]).build();
    label.set_accessible_role(gtk::AccessibleRole::Heading);
    let count = gtk::Label::builder().css_classes(["title-4", "dim-label"]).hexpand(true).xalign(0.0).build();
    let more = gtk::Button::builder().label("Show _All").use_underline(true).css_classes(["flat"]).build();
    more.set_valign(gtk::Align::Center);
    more.set_visible(false);
    head.append(&label);
    head.append(&count);
    head.append(&more);
    (head, count, more)
}

impl Part {
    fn new(title: &str) -> Self {
        let (head, count, more) = heading(title);
        let tiles = Tiles::new(COLUMNS);
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 4);
        widget.append(&head);
        widget.append(&tiles);
        Self { widget, count, more, tiles }
    }

    fn shown(&self) -> Vec<Tile> {
        self.tiles.children().into_iter().filter_map(|tile| tile.downcast().ok()).collect()
    }

    /// `is_best`: Return opens the first.
    fn show(&self, context: &Rc<Context>, things: &[Thing], total: usize, is_best: bool) {
        self.widget.set_visible(!things.is_empty());
        self.count.set_label(&total.to_string());
        let mut tiles = self.shown();
        while tiles.len() > things.len() {
            tiles.pop().inspect(|tile| tile.unparent());
        }
        while tiles.len() < things.len() {
            let tile = Tile::new(context, Look::Beside { cover: COVER, counted: true });
            if tiles.len() >= FIRST {
                tile.make_one_of_many();
            }
            self.tiles.append(&tile);
            tiles.push(tile);
        }
        for (tile, thing) in tiles.iter().zip(things) {
            tile.set(thing);
        }
        _ = tiles.first().map(|first| first.set_best(is_best));
    }
}

impl Search {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let artists = Part::new("Artists");
        let albums = Part::new("Albums");
        let (songs_head, songs_count, songs_more) = heading("Songs");
        let song_rows = gtk::ListBox::builder().activate_on_single_click(false).width_request(100).build();
        song_rows.set_css_classes(&["lines", "outset"]);
        let songs = gtk::Box::new(gtk::Orientation::Vertical, 4);
        songs.append(&songs_head);
        songs.append(&song_rows);

        let all = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(16).build();
        all.set_margin_top(8);
        all.set_margin_bottom(24);
        for part in [&artists.widget, &albums.widget, &songs] {
            all.append(part);
        }
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&Sides::new(&all))
            .build();
        let page = Rc::new(Self {
            context: context.clone(),
            frame: Frame::new(&scroller),
            text: RefCell::default(),
            artists,
            albums,
            songs,
            songs_count,
            songs_more,
            song_rows,
            listed: RefCell::default(),
            scroller: scroller.clone(),
            all: Default::default(),
            comes: RefCell::default(),
            found: RefCell::default(),
            shown: RefCell::default(),
            opens: Cell::default(),
        });
        page.frame.show_content();
        page.songs.set_visible(false);

        for (at, more) in [&page.artists.more, &page.albums.more, &page.songs_more].into_iter().enumerate() {
            let pressed = Rc::downgrade(&page);
            more.connect_clicked(move |_| {
                let Some(page) = pressed.upgrade() else { return };
                page.all[at].set(true);
                page.arrange();
                page.read_more();
            });
        }
        let adjustment = scroller.vadjustment();
        let scrolled = Rc::downgrade(&page);
        adjustment.connect_value_changed(move |_| _ = scrolled.upgrade().map(|page| page.read_more()));
        let grown = Rc::downgrade(&page);
        // Only after the layout it says where the end is.
        adjustment.connect_changed(move |_| {
            let grown = grown.clone();
            glib::idle_add_local_once(move || _ = grown.upgrade().map(|page| page.read_more()));
        });
        let played = Rc::downgrade(&page);
        page.song_rows.connect_row_activated(move |_, row| {
            let line = row.child().and_downcast::<LineView>().and_then(|view| view.line());
            if let (Some(page), Some(Line::Thing { thing, .. })) = (played.upgrade(), line) {
                page.context.play(&thing);
            }
        });
        for part in [&page.artists, &page.albums] {
            // Another number of columns.
            let paged = Rc::downgrade(&page);
            part.tiles.connect_paged(move |_, _| _ = paged.upgrade().map(|page| page.arrange()));
        }
        page
    }

    fn arrange(&self) {
        let width = self.frame.stack.width();
        let inner = width - 2 * margin(&self.frame.stack, width);
        let found = self.found.borrow();
        for (at, part) in [&self.artists, &self.albums].into_iter().enumerate() {
            let all = self.all[at].get();
            let shape = Shape { rows: if all { 0 } else { COLUMNS.rows }, ..COLUMNS };
            part.tiles.set_shape(shape);
            part.tiles.set_narrow(Shape { columns: 1, ..shape });
            let columns = if width > 0 { part.tiles.columns_in(inner) } else { COLUMNS.columns };
            let shown = part.tiles.children().len().min(COLUMNS.rows * columns);
            part.more.set_visible(!all && count(&found, KINDS[at]).1 > shown);
        }
        let songs = count(&found, FoundKind::Songs).1;
        self.songs_more.set_visible(!self.all[2].get() && songs > self.listed.borrow().len());
    }

    /// After Show All: the next ones of a kind whose end comes near.
    fn read_more(self: &Rc<Self>) {
        if self.comes.borrow().is_some() || *self.shown.borrow() != *self.text.borrow() {
            return;
        }
        let ends = [
            self.artists.widget.upcast_ref::<gtk::Widget>(),
            self.albums.widget.upcast_ref(),
            self.songs.upcast_ref(),
        ];
        let height = self.scroller.height() as f32;
        let is_near = |widget: &gtk::Widget| {
            let bounds = widget.compute_bounds(&self.scroller);
            bounds.is_some_and(|bounds| bounds.y() + bounds.height() < 2.0 * height)
        };
        let next = (0..KINDS.len()).find(|&at| {
            let (count, total) = count(&self.found.borrow(), KINDS[at]);
            self.all[at].get() && count < total && is_near(ends[at])
        });
        let Some(kind) = next.map(|at| KINDS[at]) else { return };
        let text = self.text.borrow().clone();
        let reading =
            self.context.library().search_more(&text, kind, count(&self.found.borrow(), kind).0, STEP);
        let weak = Rc::downgrade(self);
        self.comes.replace(Some(glib::spawn_future_local(async move {
            let answer = reading.await;
            let Some(page) = weak.upgrade() else { return };
            page.comes.take();
            // Without an answer the next scrolling asks again.
            if let Ok(more) = answer {
                let mut found = page.found.borrow().clone();
                add(&mut found, more, kind);
                page.show(found);
            }
        })));
    }

    pub fn search(self: &Rc<Self>, text: &str) {
        let text = text.trim();
        if *self.text.borrow() == text {
            return;
        }
        self.text.replace(text.to_owned());
        self.opens.set(false);
        self.all.iter().for_each(|all| all.set(false));
        self.clone().read();
    }

    /// Never plays.
    pub fn open_best(self: &Rc<Self>) {
        if *self.shown.borrow() != *self.text.borrow() {
            // Once the answer for this text is there. When there was none, it is asked for again.
            self.opens.set(true);
            if !self.frame.is_reading() {
                self.clone().read();
            }
            return;
        }
        let best = self.found.borrow().best;
        match best {
            Some(FoundKind::Artists) => _ = self.artists.shown().first().map(Tile::open),
            Some(FoundKind::Albums) => _ = self.albums.shown().first().map(Tile::open),
            Some(FoundKind::Songs) => _ = self.first_song().map(|song| song.open()),
            None => {}
        }
    }

    fn first_song(&self) -> Option<LineView> {
        self.song_rows.row_at_index(0)?.child().and_downcast()
    }

    fn show(&self, found: Found) {
        if *self.shown.borrow() != *self.text.borrow() {
            self.scroller.vadjustment().set_value(0.0);
        }
        let Some(best) = found.best else {
            self.found.take();
            return self.frame.say("system-search-symbolic", "No Results Found", "Try a different search.");
        };
        if *self.found.borrow() == found {
            // Another text ends Show All, also when it finds the same.
            return self.arrange();
        }
        let artists: Vec<_> = found.artists.iter().cloned().map(Thing::Artist).collect();
        let albums: Vec<_> = found.albums.iter().cloned().map(Thing::Album).collect();
        let songs = found.songs.clone();
        let total = |kind| count(&found, kind).1;
        let is = |kind| best == kind;
        self.artists.show(&self.context, &artists, total(FoundKind::Artists), is(FoundKind::Artists));
        self.albums.show(&self.context, &albums, total(FoundKind::Albums), is(FoundKind::Albums));
        self.songs.set_visible(!songs.is_empty());
        self.songs_count.set_label(&total(FoundKind::Songs).to_string());
        // Rows that stay keep the focus and their place.
        let mut listed = self.listed.borrow_mut();
        if !songs.starts_with(&listed) {
            self.song_rows.remove_all();
            listed.clear();
        }
        for (index, song) in songs.iter().enumerate().skip(listed.len()) {
            let context = self.context.clone();
            let play = Rc::new(move |line: &Line| {
                if let Line::Thing { thing, .. } = line {
                    context.play(thing);
                }
            });
            let view = LineView::new(&self.context, play);
            view.show(&song_line(song, index, 48, 36));
            self.song_rows.append(&view.into_row());
        }
        *listed = songs;
        drop(listed);
        _ = self.first_song().map(|song| song.set_best(is(FoundKind::Songs)));
        self.found.replace(found);
        self.arrange();
    }
}

/// How many of a kind are read, and how many there are.
fn count(found: &Found, kind: FoundKind) -> (usize, usize) {
    let (count, total) = match kind {
        FoundKind::Artists => (found.artists.len(), found.total.artists),
        FoundKind::Albums => (found.albums.len(), found.total.albums),
        FoundKind::Songs => (found.songs.len(), found.total.songs),
    };
    (count, total.max(count))
}

/// Puts the next ones of a kind after those that are there, none twice. Nothing new ends the list, or a library that
/// shrank would be asked for the same again and again.
fn add(found: &mut Found, more: Found, kind: FoundKind) {
    fn join<T>(all: &mut Vec<Arc<T>>, total: &mut usize, more: Vec<Arc<T>>, now: usize, id: fn(&T) -> &str) {
        let before = all.len();
        let known: HashSet<String> = all.iter().map(|one| id(one).to_owned()).collect();
        all.extend(more.into_iter().filter(|one| !known.contains(id(one))));
        *total = if all.len() > before { now } else { before };
    }
    let total = &mut found.total;
    match kind {
        FoundKind::Artists => {
            join(&mut found.artists, &mut total.artists, more.artists, more.total.artists, |artist| {
                &artist.id
            })
        }
        FoundKind::Albums => {
            join(&mut found.albums, &mut total.albums, more.albums, more.total.albums, |album| &album.id)
        }
        FoundKind::Songs => {
            join(&mut found.songs, &mut total.songs, more.songs, more.total.songs, |song| &song.id)
        }
    }
}

/// The first results, and of each kind at least as many as there were in `have`.
async fn find(library: Library, text: String, have: [usize; 3]) -> Result<Found, ReadError> {
    let mut found = library.search(&text).await?;
    for (kind, have) in KINDS.into_iter().zip(have) {
        loop {
            let (now, total) = count(&found, kind);
            if now >= have.min(total) {
                break;
            }
            let more = library.search_more(&text, kind, now, STEP).await?;
            add(&mut found, more, kind);
        }
    }
    Ok(found)
}

impl Content for Search {
    fn widget(&self) -> gtk::Widget {
        self.frame.stack.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        let text = self.text.borrow().clone();
        // What it would add to is read anew.
        _ = self.comes.take().map(|comes| comes.abort());
        if text.is_empty() {
            self.frame.stop();
            // The same words again begin at the top, too.
            self.found.take();
            self.shown.take();
            let words = "Search your library for artists, albums and songs.";
            return self.frame.say("system-search-symbolic", "Search", words);
        }
        let have = [0, 1, 2].map(|at| match self.all[at].get() {
            true => count(&self.found.borrow(), KINDS[at]).0,
            false => 0,
        });
        let finding = find(self.context.library().clone(), text, have);
        let asked = Rc::downgrade(&self);
        let finding = async move {
            let answer = finding.await;
            if answer.is_err() {
                // An answer that comes much later opens nothing.
                _ = asked.upgrade().map(|page| page.opens.set(false));
            }
            answer
        };
        read(&self, finding, |page, found| {
            page.show(found);
            page.shown.replace(page.text.borrow().clone());
            // Not over the page the user has gone to meanwhile.
            if page.opens.take() && page.frame.is_in_view() {
                page.open_best();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use segno_client::library::Totals;

    use super::*;

    fn songs(ids: std::ops::Range<usize>, total: usize) -> Found {
        let song =
            |id| serde_json::from_str(&format!(r#"{{"id":"so_{id}","title":""}}"#)).map(Arc::new).unwrap();
        Found {
            songs: ids.map(song).collect(),
            total: Totals { songs: total, ..Totals::default() },
            ..Found::default()
        }
    }

    #[test]
    fn more_results_come_after_the_first_and_none_twice() {
        let mut found = songs(0..20, 265);
        assert_eq!(count(&found, FoundKind::Songs), (20, 265));
        add(&mut found, songs(18..118, 266), FoundKind::Songs);
        assert_eq!(count(&found, FoundKind::Songs), (118, 266));
        assert_eq!(found.songs[20].id, "so_20");
        add(&mut found, songs(0..0, 266), FoundKind::Songs);
        assert_eq!(count(&found, FoundKind::Songs), (118, 118), "nothing new ends the list");
    }
}
