//! The queue at the side of the window: albums as blocks, single songs between them (REQ-QUE-01 to 05).

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use adw::prelude::*;
use gtk::{gdk, gio, glib, graphene, pango, subclass::prelude::*};
use segno_client::{
    api::{Cover, Device, Queue, Song, Writer},
    blocks::{self, Part},
    library::EarlierQueue,
    machine::{
        edit::{Edit, Place},
        lane::Press,
    },
};

use crate::{
    context::{Context, Goto},
    drag::{self, Dragged},
    menu::{self, Menu},
    player::popovers,
    playing::{Playing, named_device},
    state::About,
    thing::Thing,
    widgets::{
        album_line::AlbumLine,
        cover::CoverView,
        fade::{self, Fade},
        list::sync,
        strip::Strip,
    },
    words,
};

#[derive(Debug, Clone, PartialEq)]
enum Row {
    Album {
        id: String,
        title: String,
        artist: String,
        year: Option<i32>,
        length: String,
        cover: Option<Cover>,
    },
    Disc {
        number: u32,
        /// "Disc 2 · Live"
        title: String,
        length: String,
    },
    /// In a block, with its number and without a cover.
    Song {
        id: String,
        number: Option<u32>,
        title: String,
        /// The artist, if it is not the album's. Only Now Playing has the room.
        other: String,
        note: String,
        gone: bool,
    },
    Single {
        id: String,
        title: String,
        subtitle: String,
        cover: Option<Cover>,
        note: String,
        gone: bool,
    },
}

impl Row {
    /// What a screen reader says for it.
    fn spoken(&self) -> String {
        match self {
            Self::Album { title, artist, year, length, .. } => {
                let artist = Some(artist.clone()).filter(|artist| !artist.is_empty());
                let about = [artist, year.map(|year| year.to_string()), Some(length.clone())];
                format!("Album {title}, {}", about.into_iter().flatten().collect::<Vec<_>>().join(" · "))
            }
            Self::Disc { title, length, .. } => format!("{title}, {length}"),
            Self::Song { title, other, note, .. } if other.is_empty() => format!("{title}, {note}"),
            Self::Song { title, other, note, .. } => format!("{title}, {other}, {note}"),
            Self::Single { title, subtitle, note, .. } => format!("{title}, {subtitle}, {note}"),
        }
    }

    /// What it is, wherever it stands.
    fn key(&self) -> String {
        match self {
            Self::Album { id, .. } => format!("album {id}"),
            Self::Disc { number, .. } => format!("disc {number}"),
            Self::Song { id, .. } | Self::Single { id, .. } => id.clone(),
        }
    }

    fn is_song(&self) -> bool {
        matches!(self, Self::Song { .. } | Self::Single { .. })
    }
}

/// The rows of a queue, each with its places in it.
fn rows(
    items: &[String],
    albums: &[Option<String>],
    songs: &HashMap<String, Arc<Song>>,
    gone: &[String],
) -> Vec<(Row, Range<usize>)> {
    let mut rows = Vec::new();
    // One that is not read yet says nothing for now.
    let without =
        |id: &String| if gone.contains(id) { "No Longer in the Library".to_owned() } else { String::new() };
    for part in blocks::parts(albums) {
        match part {
            Part::Song(at) => {
                let song = songs.get(&items[at]);
                let row = Row::Single {
                    id: items[at].clone(),
                    title: song.map_or_else(|| without(&items[at]), |song| song.title.clone()),
                    subtitle: song.map(|song| Thing::Song(song.clone()).subtitle()).unwrap_or_default(),
                    cover: song.and_then(|song| song.cover.clone()),
                    note: song.map(|song| words::song_length(song.duration_ms)).unwrap_or_default(),
                    gone: gone.contains(&items[at]),
                };
                rows.push((row, at..at + 1));
            }
            Part::Album(places) => {
                let here: Vec<_> = places.clone().filter_map(|at| songs.get(&items[at])).collect();
                let first = here.first();
                let length = here.iter().map(|song| song.duration_ms).sum();
                let head = Row::Album {
                    id: albums[places.start].clone().unwrap_or_default(),
                    title: first.map(|song| song.album_name.clone()).unwrap_or_default(),
                    artist: first.map(|song| song.album_artist_name.clone()).unwrap_or_default(),
                    year: first.and_then(|song| song.year),
                    length: words::length(length),
                    cover: first.and_then(|song| song.cover.clone()),
                };
                rows.push((head, places.clone()));
                let disc = |at: usize| songs.get(&items[at]).and_then(|song| song.disc).unwrap_or(1);
                let discs: Vec<_> = places.clone().map(disc).collect();
                let begins = 1 + discs.windows(2).filter(|pair| pair[0] != pair[1]).count();
                // A disc that would get a second heading, as with Shuffle, says less than none.
                let several = begins > 1 && begins == discs.iter().collect::<HashSet<_>>().len();
                for at in places.clone() {
                    if several && (at == places.start || disc(at) != disc(at - 1)) {
                        let end = (at..places.end).find(|&next| disc(next) != disc(at)).unwrap_or(places.end);
                        let length = (at..end)
                            .filter_map(|at| songs.get(&items[at]))
                            .map(|song| song.duration_ms)
                            .sum();
                        let name = songs.get(&items[at]).and_then(|song| song.disc_subtitle.as_deref());
                        let number = disc(at);
                        let title = match name.filter(|name| !name.is_empty()) {
                            Some(name) => format!("Disc {number} · {name}"),
                            None => format!("Disc {number}"),
                        };
                        rows.push((Row::Disc { number, title, length: words::length(length) }, at..end));
                    }
                    let song = songs.get(&items[at]);
                    let row = Row::Song {
                        id: items[at].clone(),
                        number: song.and_then(|song| song.track),
                        title: song.map_or_else(|| without(&items[at]), |song| song.title.clone()),
                        other: song
                            .filter(|song| song.artist_name != song.album_artist_name)
                            .map(|song| song.artist_name.clone())
                            .unwrap_or_default(),
                        note: song.map(|song| words::song_length(song.duration_ms)).unwrap_or_default(),
                        gone: gone.contains(&items[at]),
                    };
                    rows.push((row, at..at + 1));
                }
            }
        }
    }
    rows
}

/// What the part of the queue that plays is.
#[derive(Debug, Clone, PartialEq)]
pub enum Of {
    Album(String),
    Playlist(String),
    /// The single songs between two albums.
    Singles,
}

/// The part of the queue that plays (REQ-QUE-08).
pub fn part(queue: &Queue, now: usize) -> (Of, Range<usize>) {
    if let Some(id) = queue.playlist_id.clone().filter(|_| !queue.name.trim().is_empty()) {
        return (Of::Playlist(id), 0..queue.items.len());
    }
    let albums = album_ids(queue);
    let (places, is_album) = run(&albums, now);
    let album = albums.get(places.start).cloned().flatten().filter(|_| is_album);
    (album.map_or(Of::Singles, Of::Album), places)
}

/// A list of another length would belong to other songs.
fn album_ids(queue: &Queue) -> Vec<Option<String>> {
    let is_whole = queue.album_ids.len() == queue.items.len();
    if is_whole { queue.album_ids.clone() } else { vec![None; queue.items.len()] }
}

/// The part with the song at `now`, else the first, and whether it is an album.
fn run(albums: &[Option<String>], now: usize) -> (Range<usize>, bool) {
    let mut singles = 0..0;
    for part in blocks::parts(albums) {
        match part {
            Part::Song(at) if singles.end == at => singles.end += 1,
            Part::Song(at) => singles = at..at + 1,
            Part::Album(places) => {
                if singles.contains(&now) || (now >= albums.len() && !singles.is_empty()) {
                    return (singles, false);
                }
                if places.contains(&now) || now >= albums.len() {
                    return (places, true);
                }
            }
        }
    }
    (singles, false)
}

/// What a row is, and which of several.
type RowKey = (String, usize);

/// Rows that make room for others, or close a gap.
struct Shift {
    /// Where the rows in sight were, by what they are and which of several.
    old: HashMap<RowKey, f32>,
    /// All that were there.
    known: HashSet<RowKey>,
    /// The new places are known.
    is_laid: bool,
    /// How far it is, from 0 to 1.
    part: f32,
    animation: adw::TimedAnimation,
}

/// Farther down than any song can be, so that the list stays at its top.
const AT_TOP: f32 = f32::MAX;

/// A song that is kept where it was seen.
struct Staying {
    index: usize,
    top: f32,
    clock: gdk::FrameClock,
    handler: glib::SignalHandlerId,
}

/// Where the song at `index` is after a change. Not known for those between the first and the last change.
fn index_now(old: &[String], new: &[String], index: usize) -> Option<usize> {
    let same = old.iter().zip(new).take_while(|(old, new)| old == new).count();
    if index < same {
        return Some(index);
    }
    let from_end = old.len().checked_sub(index)?;
    let is_same = from_end <= new.len() - same && old[index..] == new[new.len() - from_end..];
    is_same.then(|| new.len() - from_end)
}

/// Several copies of a song are told apart by their order.
fn keys(rows: impl Iterator<Item = String>) -> Vec<RowKey> {
    let mut counts = HashMap::<String, usize>::new();
    rows.map(|key| {
        let count = counts.entry(key.clone()).or_default();
        *count += 1;
        (key, *count)
    })
    .collect()
}

/// Where a group lands when it is dropped into the gap before `gap`, counted without the group itself. `None`: it would
/// stay where it is.
fn landing(gap: usize, indices: &[usize]) -> Option<usize> {
    let first = *indices.first()?;
    let together = indices.windows(2).all(|pair| pair[1] == pair[0] + 1);
    if together && (first..=first + indices.len()).contains(&gap) {
        return None;
    }
    Some(gap - indices.iter().filter(|&&index| index < gap).count())
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct QueueRow {
        pub item: glib::WeakRef<gtk::ListItem>,
        pub cover: OnceCell<CoverView>,
        pub number: gtk::Label,
        pub speaker: gtk::Image,
        pub title: gtk::Label,
        pub subtitle: gtk::Label,
        /// Instead of it for an album.
        pub about: AlbumLine,
        pub note: gtk::Label,
        pub column: OnceCell<std::rc::Weak<super::QueueList>>,
        /// How far it is from its place when a movement begins, or that it was not there.
        pub offset: Cell<f32>,
        pub is_new: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for QueueRow {
        const NAME: &'static str = "SegnoQueueRow";
        type Type = super::QueueRow;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for QueueRow {}
    impl WidgetImpl for QueueRow {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let left = self.column.get().and_then(std::rc::Weak::upgrade).map_or(0.0, |column| column.left());
            let away = self.offset.get() * left;
            if away == 0.0 && (left == 0.0 || !self.is_new.get()) {
                return self.parent_snapshot(snapshot);
            }
            snapshot.translate(&graphene::Point::new(0.0, away));
            snapshot.push_opacity(if self.is_new.get() { f64::from(1.0 - left) } else { 1.0 });
            self.parent_snapshot(snapshot);
            snapshot.pop();
        }
    }
    impl BoxImpl for QueueRow {}
}

glib::wrapper! {
    pub struct QueueRow(ObjectSubclass<imp::QueueRow>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl QueueRow {
    fn new(context: &Rc<Context>) -> Self {
        let row: Self = glib::Object::builder().property("spacing", 10).build();
        row.add_css_class("queue-row");
        let imp = row.imp();
        let cover = CoverView::sized(&context.pictures, 32);
        imp.number.set_xalign(1.0);
        imp.number.set_width_request(20);
        imp.number.set_css_classes(&["dim-label", "numeric", "time"]);
        for label in [&imp.title, &imp.subtitle] {
            label.set_xalign(0.0);
            label.set_ellipsize(pango::EllipsizeMode::End);
        }
        imp.subtitle.set_css_classes(&["caption", "dim-label"]);
        imp.about.set_css_classes(&["caption", "dim-label"]);
        imp.note.set_css_classes(&["dim-label", "numeric", "time"]);
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        words.set_valign(gtk::Align::Center);
        words.append(&imp.title);
        words.append(&imp.subtitle);
        words.append(&imp.about);
        row.append(&cover);
        row.append(&imp.number);
        row.append(&imp.speaker);
        row.append(&words);
        row.append(&imp.note);
        let _ = imp.cover.set(cover);
        row
    }

    fn position(&self) -> Option<u32> {
        let position = self.imp().item.upgrade()?.position();
        (position != gtk::INVALID_LIST_POSITION).then_some(position)
    }

    fn show(&self, row: &Row, is_beside_cover: bool) {
        let imp = self.imp();
        let Some(cover) = imp.cover.get() else { return };
        let (height, side, title, subtitle, note) = match row {
            Row::Album { title, .. } => (60, 44, title.clone(), "", ""),
            Row::Disc { title, length, .. } => {
                (if is_beside_cover { 32 } else { 28 }, 0, title.clone(), "", length.as_str())
            }
            Row::Song { title, other, note, .. } if is_beside_cover => {
                (if other.is_empty() { 40 } else { 48 }, 0, title.clone(), other.as_str(), note.as_str())
            }
            Row::Song { title, note, .. } => (28, 0, title.clone(), "", note.as_str()),
            Row::Single { title, subtitle, note, .. } => {
                let (height, side) = if is_beside_cover { (52, 36) } else { (46, 32) };
                (height, side, title.clone(), subtitle.as_str(), note.as_str())
            }
        };
        self.set_height_request(height);
        cover.set_visible(side > 0);
        if let Row::Album { cover: shown, .. } | Row::Single { cover: shown, .. } = row {
            cover.set_side(side);
            cover.show_other(shown.as_ref(), "segno-music-symbolic");
        }
        imp.number.set_visible(matches!(row, Row::Song { .. }));
        if let Row::Song { number, .. } = row {
            imp.number.set_label(&number.map_or("–".into(), |number| number.to_string()));
        }
        imp.title.set_label(&title);
        imp.subtitle.set_label(subtitle);
        imp.subtitle.set_visible(!subtitle.is_empty());
        imp.about.set_visible(matches!(row, Row::Album { .. }));
        if let Row::Album { artist, year, length, .. } = row {
            imp.about.show(artist, *year, length);
        }
        imp.note.set_label(note);
        let classes: &[&str] = match row {
            Row::Album { .. } => &["heading"],
            Row::Disc { .. } => &["caption-heading", "dim-label"],
            Row::Song { gone: true, .. } | Row::Single { gone: true, .. } => &["dim-label"],
            _ => &[],
        };
        imp.title.set_css_classes(classes);
    }

    /// The song the queue is at, with a sign for what plays it.
    fn mark(&self, row: &Row, playing: Option<&Playing>) {
        let imp = self.imp();
        let now = playing.is_some();
        if now {
            imp.title.add_css_class("accent")
        } else {
            imp.title.remove_css_class("accent")
        }
        imp.number.set_visible(matches!(row, Row::Song { .. }) && !now);
        imp.speaker.set_visible(now);
        imp.speaker.set_width_request(if matches!(row, Row::Song { .. }) { 20 } else { -1 });
        if let Some(playing) = playing {
            playing.show_in(&imp.speaker);
        }
    }
}

/// The queue at the side of the window.
pub struct QueueColumn {
    pub widget: adw::ToolbarView,
    /// The twin of the one in the page's title bar, which is there while the column is closed.
    pub toggle: gtk::ToggleButton,
    pub list: Rc<QueueList>,
}

/// The songs of the queue: all of them in the column, the part that plays in Now Playing.
pub struct QueueList {
    pub stack: gtk::Stack,
    context: Rc<Context>,
    /// In Now Playing.
    is_beside_cover: bool,
    part: RefCell<Option<(Of, Range<usize>)>>,
    list: gtk::ListView,
    scroller: gtk::ScrolledWindow,
    store: gio::ListStore,
    selection: gtk::MultiSelection,
    /// The places of each row in the queue.
    places: RefCell<Vec<Range<usize>>>,
    views: RefCell<Vec<glib::WeakRef<QueueRow>>>,
    /// What is in the list: the queue and its items.
    shown: RefCell<(String, Vec<String>)>,
    songs: RefCell<Arc<HashMap<String, Arc<Song>>>>,
    /// Songs of the queue that Segno does not have any more.
    gone: RefCell<Arc<[String]>>,
    /// The song that plays.
    song: RefCell<Option<String>>,
    /// The row the line of a drag is at, and whether it is under it.
    line: RefCell<Option<(glib::WeakRef<QueueRow>, bool)>>,
    selecting: Cell<bool>,
    shift: RefCell<Option<Shift>>,
    /// The list is on its way to the current song.
    showing: RefCell<Option<gtk::TickCallbackId>>,
    /// Waits for the layout, to keep a song where it was seen.
    staying: RefCell<Option<Staying>>,
}

impl QueueColumn {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let title = gtk::Label::new(Some("Queue"));
        title.add_css_class("heading");
        title.set_margin_start(6);
        let header = adw::HeaderBar::builder().show_title(false).build();
        header.pack_start(&title);
        let toggle = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-right-symbolic")
            .tooltip_text("Queue")
            .active(true)
            .build();
        header.pack_end(&toggle);
        header.pack_end(&queues_button(context));
        // There is no room for the title and a DJ's name. The list still says it to a screen reader.
        let dj = popovers::DjButton::new(context);
        dj.widget.add_css_class("narrow");
        dj.name().bind_property("visible", &title, "visible").sync_create().invert_boolean().build();
        header.pack_end(&dj.widget);

        let list = QueueList::new(context, false);
        let widget = adw::ToolbarView::builder().content(&list.stack).build();
        widget.add_top_bar(&header);
        let weak = Rc::downgrade(&list);
        context.state.on(About::Live, &widget, move |_, _| _ = weak.upgrade().map(|list| list.follow()));
        list.follow();
        Rc::new(Self { widget, toggle, list })
    }
}

impl QueueList {
    pub fn new(context: &Rc<Context>, is_beside_cover: bool) -> Rc<Self> {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::MultiSelection::new(Some(store.clone()));
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::new(Some(selection.clone()), Some(factory.clone()));
        list.set_css_classes(&["lines", if is_beside_cover { "beside-cover" } else { "queue" }]);
        list.set_tab_behavior(gtk::ListTabBehavior::Item);
        list.update_property(&[gtk::accessible::Property::Label("Queue")]);
        let scroller =
            gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&list).build();
        let dj = gtk::MenuButton::builder()
            .label("Start a _DJ")
            .use_underline(true)
            .halign(gtk::Align::Center)
            .build();
        dj.add_css_class("pill");
        let weak = Rc::downgrade(context);
        dj.set_create_popup_func(move |button| {
            button.set_popover(weak.upgrade().map(|context| popovers::dj_popover(&context)).as_ref());
        });
        let empty = adw::StatusPage::builder()
            .icon_name("segno-playlist-symbolic")
            .title("Nothing Queued")
            .description("Drag albums, songs or artists here,\nor let a DJ choose.")
            .child(&dj)
            .css_classes(["compact"])
            .build();
        let stack = gtk::Stack::builder().css_classes(["queue-place"]).build();
        if is_beside_cover {
            stack.add_named(&Fade::new(&scroller), Some("list"));
        } else {
            stack.add_named(&scroller, Some("list"));
        }
        stack.add_named(&empty, Some("empty"));

        let column = Rc::new(Self {
            stack,
            context: context.clone(),
            is_beside_cover,
            part: RefCell::default(),
            list,
            scroller,
            store,
            selection,
            places: RefCell::default(),
            views: RefCell::default(),
            shown: RefCell::default(),
            songs: RefCell::default(),
            gone: RefCell::default(),
            song: RefCell::default(),
            line: RefCell::default(),
            selecting: Cell::default(),
            shift: RefCell::default(),
            showing: RefCell::default(),
            staying: RefCell::default(),
        });
        column.make_rows(&factory);
        column.follow_input();
        column.accept_drops();
        // Rows that nobody sees are not marked, as under Now Playing.
        let weak = Rc::downgrade(&column);
        column.list.connect_map(move |_| _ = weak.upgrade().map(|column| column.follow()));
        let weak = Rc::downgrade(&column);
        column.stack.connect_map(move |_| _ = weak.upgrade().map(|column| column.show_current()));
        column
    }

    fn make_rows(self: &Rc<Self>, factory: &gtk::SignalListItemFactory) {
        let weak = Rc::downgrade(self);
        factory.connect_setup(move |_, item| {
            let (Some(item), Some(column)) = (item.downcast_ref::<gtk::ListItem>(), weak.upgrade()) else {
                return;
            };
            let view = QueueRow::new(&column.context);
            view.imp().item.set(Some(item));
            let _ = view.imp().column.set(Rc::downgrade(&column));
            item.set_child(Some(&view));
            column.make_draggable(&view);
            let (of, asked) = (Rc::downgrade(&column), view.downgrade());
            let context = column.context.clone();
            menu::attach_with(&view, move |_, _| {
                Some(of.upgrade()?.row_menu(&context, asked.upgrade()?.position()?))
            });
            let mut views = column.views.borrow_mut();
            views.retain(|view| view.upgrade().is_some());
            views.push(view.downgrade());
        });
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let (Some(item), Some(column)) = (item.downcast_ref::<gtk::ListItem>(), weak.upgrade()) else {
                return;
            };
            let row = item.item().and_downcast::<glib::BoxedAnyObject>();
            if let (Some(row), Some(view)) = (row, item.child().and_downcast::<QueueRow>()) {
                let row = row.borrow::<Row>();
                // An album's row stands for its songs, which are what is selected.
                item.set_selectable(row.is_song());
                item.set_activatable(row.is_song());
                view.imp().offset.set(0.0);
                view.imp().is_new.set(false);
                view.show(&row, column.is_beside_cover);
                column.mark_row(&view, &row);
            }
        });
    }

    fn make_draggable(self: &Rc<Self>, view: &QueueRow) {
        let (weak, of) = (view.downgrade(), Rc::downgrade(self));
        drag::source(view, &self.context, move || {
            let (view, column) = (weak.upgrade()?, of.upgrade()?);
            let position = view.position()?;
            let indices = column.meant(position);
            let title = match &*column.row(position)?.borrow::<Row>() {
                Row::Album { title, .. } if !column.selection.is_selected(position + 1) => title.clone(),
                Row::Song { title, .. } | Row::Single { title, .. } if indices.len() == 1 => title.clone(),
                _ => words::songs(indices.len()),
            };
            let song_ids = column.ids(&indices);
            let cover = column.songs.borrow().get(song_ids.first()?).and_then(|song| song.cover.clone());
            Some(drag::Load { what: Dragged::Queue { indices, song_ids }, title, cover })
        });
        let click = gtk::GestureClick::new();
        let (weak, of) = (view.downgrade(), Rc::downgrade(self));
        click.connect_released(move |click, _, _, _| {
            let Some((view, column)) = weak.upgrade().zip(of.upgrade()) else { return };
            let Some(position) = view.position() else { return };
            let is_album =
                column.row(position).is_some_and(|row| matches!(&*row.borrow::<Row>(), Row::Album { .. }));
            if is_album {
                let add = click.current_event_state().contains(gdk::ModifierType::CONTROL_MASK);
                column.select_album(position, add);
                // A click does that only for rows which can be selected. The keys are for what was chosen.
                view.parent().inspect(|row| _ = row.grab_focus());
            }
        });
        view.add_controller(click);
    }

    fn follow_input(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.list.connect_activate(move |_, position| _ = weak.upgrade().map(|column| column.play(position)));
        let weak = Rc::downgrade(self);
        self.selection
            .connect_selection_changed(move |_, _, _| _ = weak.upgrade().map(|column| column.mark_albums()));
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(column) = weak.upgrade() else { return glib::Propagation::Proceed };
            let is_alone = !state.intersects(gtk::accelerator_get_default_mod_mask());
            match key {
                gdk::Key::Delete | gdk::Key::KP_Delete | gdk::Key::BackSpace if is_alone => {
                    let selected = column.selected();
                    column.remove(&selected, column.ids(&selected));
                    glib::Propagation::Stop
                }
                gdk::Key::Escape if !column.selected().is_empty() => {
                    column.selection.unselect_all();
                    glib::Propagation::Stop
                }
                gdk::Key::Up
                | gdk::Key::KP_Up
                | gdk::Key::Down
                | gdk::Key::KP_Down
                | gdk::Key::Home
                | gdk::Key::KP_Home
                | gdk::Key::Page_Up
                | gdk::Key::KP_Page_Up
                | gdk::Key::Page_Down
                | gdk::Key::KP_Page_Down
                    if is_alone =>
                {
                    // Once GTK has moved the focus, and before the next key.
                    glib::idle_add_local_full(glib::Priority::HIGH, move || {
                        column.select_reached();
                        glib::ControlFlow::Break
                    });
                    glib::Propagation::Proceed
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.list.add_controller(keys);
        // Below the last row.
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(self);
        click.connect_released(move |_, _, _, y| {
            let Some(column) = weak.upgrade() else { return };
            if column.view_at(y).is_none() {
                column.selection.unselect_all();
            }
        });
        self.list.add_controller(click);
    }

    // What is in the list.

    pub fn follow(self: &Rc<Self>) {
        let state = &self.context.state;
        let (view, songs) = (state.view(), state.songs());
        let queue = view.queue.as_ref().filter(|queue| !queue.items.is_empty());
        self.stack.set_visible_child_name(if queue.is_some() { "list" } else { "empty" });
        let (id, items) = queue.map(|queue| (queue.id.clone(), queue.items.clone())).unwrap_or_default();
        let now = state.now().as_ref().map_or(0, |now| now.index);
        let part = queue.filter(|_| self.is_beside_cover).map(|queue| part(queue, now));
        let of = |part: &Option<(Of, _)>| part.as_ref().map(|(of, _)| of.clone());
        let part_before = self.part.replace(part.clone());
        let other = self.shown.borrow().0 != id || of(&part_before) != of(&part);
        let changed = self.shown.borrow().1 != items || part_before != part;
        let high = self.scroller.height() as f32;
        let was_seen =
            self.is_beside_cover && self.marked().is_some_and(|(top, end)| end > 0.0 && top < high);
        let song = state.now().as_ref().map(|now| now.song_id.clone());
        // Its row gets its words only now, as after the start. All rows are other ones then, and the list is at its top.
        let is_read = |songs: &HashMap<_, _>| song.as_ref().is_some_and(|song| songs.contains_key(song));
        let is_first = !is_read(&self.songs.borrow()) && is_read(&songs);
        let missing = state.missing();
        if other || changed || !Arc::ptr_eq(&self.songs.borrow(), &songs) || *self.gone.borrow() != missing {
            let is_playlist = matches!(part, Some((Of::Playlist(_), _)));
            let albums = queue.filter(|_| !is_playlist).map(album_ids);
            let albums = albums.unwrap_or_else(|| vec![None; items.len()]);
            self.gone.replace(missing);
            let mut made = rows(&items, &albums, &songs, &self.gone.borrow());
            if let Some((_, part)) = &part {
                // What is above the list says the album.
                made.retain(|(row, places)| {
                    part.contains(&places.start) && !matches!(row, Row::Album { .. })
                });
            }
            let (rows, places): (Vec<_>, Vec<_>) = made.into_iter().unzip();
            // One of several copies cannot be told from the others.
            let mut selected = if other { Vec::new() } else { self.ids(&self.selected()) };
            let count = |id: &String| self.shown.borrow().1.iter().filter(|other| *other == id).count();
            selected.retain(|id| count(id) == 1);
            let song_now = |(top, index)| Some((top, index_now(&self.shown.borrow().1, &items, index)?));
            let stays = if other {
                None
            } else if self.is_at_top() {
                // What comes in above is seen then.
                places.first().map(|first| (AT_TOP, first.start))
            } else {
                self.seen().into_iter().find_map(song_now)
            };
            self.places.replace(places);
            self.shown.replace((id, items));
            self.songs.replace(songs);
            // After Skip Album the list goes to the song at once.
            let is_skipped = state.is_dj() && *self.song.borrow() != song;
            let moves = !other && changed && self.list.is_mapped() && !is_skipped;
            let moves = moves && self.list.settings().is_gtk_enable_animations();
            let before = moves.then(|| self.places_seen());
            // Also for the names of new songs, which come later and bring headings with them.
            if sync(&self.store, rows) {
                if self.showing.borrow().is_some() {
                    self.show_current();
                } else {
                    // Also when the song that waited is gone: another one would come to its place.
                    self.let_go();
                    _ = stays.map(|(top, index)| self.stay(index, top));
                }
            }
            if let Some((old, known)) = before {
                self.shift_from(old, known);
            }
            self.select_again(&selected);
        }
        for view in &self.held() {
            if let Some(row) = view.position().and_then(|position| self.row(position)) {
                self.mark_row(view, &row.borrow::<Row>());
            }
        }
        // Without the skipped album, the song that plays may be far from where the list was.
        let is_next = self.song.replace(song.clone()) != song;
        // The list beside the cover goes along, unless somebody has scrolled away from the song.
        let is_whole = || self.marked().is_some_and(|(top, end)| top >= 0.0 && end <= high - fade::HEIGHT);
        if other || is_first || is_next && (changed && state.is_dj() || was_seen && !is_whole()) {
            self.show_current();
        }
    }

    /// The upper and lower edge of the row that is marked as playing.
    fn marked(&self) -> Option<(f32, f32)> {
        let view = self.bound().into_iter().find(|view| view.imp().speaker.is_visible())?;
        let top = view.compute_point(&self.scroller, &graphene::Point::zero())?.y();
        Some((top, top + view.height() as f32))
    }

    fn keys(&self) -> Vec<RowKey> {
        let rows = (0..self.store.n_items()).filter_map(|position| self.row(position));
        keys(rows.map(|row| row.borrow::<Row>().key()))
    }

    /// Where the rows are seen, and which there are.
    fn places_seen(&self) -> (HashMap<RowKey, f32>, HashSet<RowKey>) {
        let (keys, left) = (self.keys(), self.left());
        let seen = self.bound().into_iter().filter_map(|view| {
            let top = view.compute_point(&self.scroller, &graphene::Point::zero())?.y();
            Some((keys.get(view.position()? as usize)?.clone(), top + view.imp().offset.get() * left))
        });
        (seen.collect(), keys.into_iter().collect())
    }

    fn is_at_top(&self) -> bool {
        let staying = self.staying.borrow().as_ref().map(|staying| staying.top >= AT_TOP);
        staying.unwrap_or_else(|| self.scroller.vadjustment().value() <= 0.0)
    }

    /// The songs in view from the top: where they are seen, and their index.
    fn seen(&self) -> Vec<(f32, usize)> {
        // Before the layout after a change the rows are not at their places yet.
        if let Some(Staying { index, top, .. }) = &*self.staying.borrow() {
            return vec![(*top, *index)];
        }
        let place = |view: QueueRow| {
            let top = view.compute_point(&self.scroller, &graphene::Point::zero())?.y();
            let position = view.position().filter(|_| top >= 0.0)?;
            self.row(position).filter(|row| row.borrow::<Row>().is_song())?;
            Some((top, self.places.borrow().get(position as usize)?.start))
        };
        let mut seen: Vec<_> = self.bound().into_iter().filter_map(place).collect();
        seen.sort_by(|one, other| one.0.total_cmp(&other.0));
        seen
    }

    /// Keeps the song at `index` where it was seen. GTK holds on to any row, so that many new songs after the one that
    /// plays would push it out of sight.
    fn stay(self: &Rc<Self>, index: usize, top: f32) {
        let Some((position, clock)) = self.position_of(index).zip(self.list.frame_clock()) else { return };
        if !self.list.is_mapped() {
            return;
        }
        // So that it has a row.
        self.list.scroll_to(position, gtk::ListScrollFlags::NONE, None);
        let weak = Rc::downgrade(self);
        // After GTK's own layout and before the picture is drawn: GTK lays out again in the same frame. Only once, for it
        // does that four times at most.
        let handler = clock.connect_layout(move |_| {
            let Some(column) = weak.upgrade() else { return };
            column.let_go();
            let is_it = |view: &QueueRow| view.position() == Some(position);
            let view = column.bound().into_iter().find(is_it).filter(|_| column.list.is_mapped());
            let now = view.and_then(|view| view.compute_point(&column.scroller, &graphene::Point::zero()));
            if let Some(now) = now {
                // By the difference, so that a scroll in the same frame is all that can be undone.
                let adjustment = column.scroller.vadjustment();
                adjustment.set_value(adjustment.value() + f64::from(now.y() - top));
            }
        });
        self.staying.replace(Some(Staying { index, top, clock, handler }));
    }

    /// No song is kept where it was any more.
    fn let_go(&self) {
        if let Some(Staying { clock, handler, .. }) = self.staying.take() {
            clock.disconnect(handler);
        }
    }

    /// Where the row of a song is in the list.
    fn position_of(&self, index: usize) -> Option<u32> {
        let is_it = |(position, places): (u32, &Range<usize>)| {
            let is_song = self.row(position).is_some_and(|row| row.borrow::<Row>().is_song());
            (is_song && places.start == index).then_some(position)
        };
        (0..).zip(&*self.places.borrow()).find_map(is_it)
    }

    /// Every row goes from where it was to its place.
    fn shift_from(self: &Rc<Self>, old: HashMap<RowKey, f32>, known: HashSet<RowKey>) {
        let weak = Rc::downgrade(self);
        let target = adw::CallbackAnimationTarget::new(move |part| {
            let Some(column) = weak.upgrade() else { return };
            if let Some(shift) = &mut *column.shift.borrow_mut() {
                shift.part = part as f32;
            }
            column.bound().iter().for_each(WidgetExt::queue_draw);
        });
        let slow =
            crate::names::test_setting("SEGNO_APP_SLOW").and_then(|times| times.parse().ok()).unwrap_or(1.0);
        let animation = adw::TimedAnimation::builder()
            .widget(&self.list)
            .value_from(0.0)
            .value_to(1.0)
            .duration((200.0 * slow) as u32)
            .easing(adw::Easing::EaseOutCubic)
            .target(&target)
            .build();
        let shift = Shift { old, known, is_laid: false, part: 0.0, animation: animation.clone() };
        if let Some(before) = self.shift.replace(Some(shift)) {
            before.animation.pause();
        }
        self.bound().iter().for_each(WidgetExt::queue_draw);
        animation.play();
    }

    /// How much of the way the rows still have, from 1 to 0. Asked when they are drawn, so their places are known.
    fn left(&self) -> f32 {
        let Ok(mut shift) = self.shift.try_borrow_mut() else { return 0.0 };
        let Some(shift) = &mut *shift else { return 0.0 };
        if !shift.is_laid {
            shift.is_laid = true;
            let keys = self.keys();
            let top = |view: &QueueRow| {
                view.compute_point(&self.scroller, &graphene::Point::zero()).map_or(0.0, |point| point.y())
            };
            let mut views: Vec<_> = self.bound().into_iter().map(|view| (top(&view), view)).collect();
            views.sort_by(|one, other| one.0.total_cmp(&other.0));
            let own = |(top, view): &(f32, QueueRow)| {
                let key = keys.get(view.position()? as usize)?;
                Some((shift.old.get(key).map(|old| old - top), shift.known.contains(key)))
            };
            let found: Vec<_> = views.iter().map(own).collect();
            for (index, (_, view)) in views.iter().enumerate() {
                let (offset, known) = found[index].unwrap_or((None, true));
                // One that was out of sight comes along with its neighbour.
                let near = found[..index].iter().rev().chain(&found[index..]).find_map(|other| (*other)?.0);
                let offset = offset.or(near.filter(|_| known)).unwrap_or(0.0);
                view.imp().offset.set(offset);
                view.imp().is_new.set(!known);
            }
        }
        1.0 - shift.part
    }

    /// Songs that were moved are other rows now. Those that are there only once can be found again.
    fn select_again(&self, song_ids: &[String]) {
        if song_ids.is_empty() || self.selected().len() == song_ids.len() {
            return;
        }
        let items = &self.shown.borrow().1;
        for (position, places) in (0..).zip(&*self.places.borrow()) {
            let id = &items[places.start];
            let is_song = self.row(position).is_some_and(|row| row.borrow::<Row>().is_song());
            if is_song && song_ids.contains(id) && items.iter().filter(|other| *other == id).count() == 1 {
                self.selection.select_item(position, false);
            }
        }
    }

    fn mark_row(&self, view: &QueueRow, row: &Row) {
        let index = self.context.state.now().as_ref().map(|now| now.index);
        let place = view
            .position()
            .and_then(|position| self.places.borrow().get(position as usize).map(|at| at.start));
        let is_now = row.is_song() && place.is_some() && place == index;
        let playing = is_now.then(|| self.context.state.playing());
        if let Some(item) = view.imp().item.upgrade() {
            let words = [Some(row.spoken()), playing.as_ref().map(Playing::words)];
            item.set_accessible_label(&words.into_iter().flatten().collect::<Vec<_>>().join(", "));
        }
        view.mark(row, playing.as_ref());
        self.mark_album(view);
    }

    fn row(&self, position: u32) -> Option<glib::BoxedAnyObject> {
        self.store.item(position).and_downcast()
    }

    /// Also those that GTK keeps ready out of sight, because they come into view as they are.
    fn held(&self) -> Vec<QueueRow> {
        let is_seen = self.list.is_mapped();
        self.views.borrow().iter().filter_map(glib::WeakRef::upgrade).filter(|_| is_seen).collect()
    }

    fn bound(&self) -> Vec<QueueRow> {
        self.views.borrow().iter().filter_map(glib::WeakRef::upgrade).filter(WidgetExt::is_mapped).collect()
    }

    fn view_at(&self, y: f64) -> Option<(QueueRow, f64)> {
        self.bound().into_iter().find_map(|view| {
            let top = view.compute_point(&self.list, &graphene::Point::zero())?.y();
            let within = y - f64::from(top);
            (0.0..f64::from(view.height())).contains(&within).then_some((view, within))
        })
    }

    /// The current song in the middle, or a third down beside the cover.
    pub fn show_current(self: &Rc<Self>) {
        self.let_go();
        let index = self.context.state.now().as_ref().map(|now| now.index);
        let Some(position) = index.and_then(|index| self.position_of(index)) else { return };
        let (weak, views) = (Rc::downgrade(self), self.views.borrow().clone());
        let part = if self.is_beside_cover { 3.0 } else { 2.0 };
        // A list that has no height yet, as when it is opened for the first time, forgets where it was to go. The row
        // has its place one frame after that.
        let is_sent = Cell::new(false);
        let showing = self.list.add_tick_callback(move |list, _| {
            let Some(column) = weak.upgrade().filter(|_| list.is_mapped()) else {
                _ = weak.upgrade().map(|column| column.showing.take());
                return glib::ControlFlow::Break;
            };
            if list.height() == 0 {
                return glib::ControlFlow::Continue;
            }
            if !is_sent.replace(true) {
                list.scroll_to(position, gtk::ListScrollFlags::NONE, None);
                return glib::ControlFlow::Continue;
            }
            let mut views = views.iter().filter_map(glib::WeakRef::upgrade).filter(WidgetExt::is_mapped);
            let view = views.find(|view| view.position() == Some(position));
            let top = view.and_then(|view| view.compute_point(list, &graphene::Point::zero()));
            if let Some(top) = top {
                let adjustment = column.scroller.vadjustment();
                let (at, page) = (adjustment.value(), adjustment.page_size());
                adjustment.set_value(at + f64::from(top.y()) - page / part);
            }
            column.showing.take();
            glib::ControlFlow::Break
        });
        // Two in one frame would scroll twice as far.
        _ = self.showing.replace(Some(showing)).map(gtk::TickCallbackId::remove);
    }

    // Selecting.

    /// The songs. Ctrl+A and Shift over a heading select its row too.
    fn selected(&self) -> Vec<usize> {
        let selected = self.selection.selection();
        let places = self.places.borrow();
        let index = |position| {
            let is_song = self.row(position)?.borrow::<Row>().is_song();
            places.get(position as usize).filter(|_| is_song).map(|places| places.start)
        };
        (0..selected.size() as u32).filter_map(|nth| index(selected.nth(nth))).collect()
    }

    fn ids(&self, indices: &[usize]) -> Vec<String> {
        let shown = self.shown.borrow();
        indices.iter().filter_map(|&index| shown.1.get(index).cloned()).collect()
    }

    /// The rows of an album's songs, without those of its discs.
    fn album_rows(&self, position: u32) -> Vec<u32> {
        let places = self.places.borrow();
        let Some(album) = places.get(position as usize) else { return Vec::new() };
        let inside = (position + 1..).zip(places.iter().skip(position as usize + 1));
        let inside = inside.take_while(|(_, places)| places.start < album.end).map(|(position, _)| position);
        inside
            .filter(|&position| self.row(position).is_some_and(|row| row.borrow::<Row>().is_song()))
            .collect()
    }

    fn select_album(&self, position: u32, add: bool) {
        let songs = self.album_rows(position);
        let all = songs.iter().all(|&song| self.selection.is_selected(song));
        self.selecting.set(true);
        if let Some(first) = songs.first().filter(|_| !add) {
            // Alone, and by the list's own action: Shift with an arrow key starts there next.
            let _ = self.list.activate_action("list.select-item", Some(&(*first, false, false).to_variant()));
        }
        for song in songs {
            if add && all {
                self.selection.unselect_item(song)
            } else {
                self.selection.select_item(song, false)
            };
        }
        self.selecting.set(false);
        self.mark_albums();
    }

    /// GTK selects only songs. On a heading it would leave the song before selected, and Delete would take that one.
    fn select_reached(&self) {
        let view = self.list.focus_child().and_then(|row| row.first_child()).and_downcast::<QueueRow>();
        let Some(position) = view.and_then(|view| view.position()) else { return };
        match self.row(position).as_ref().map(|row| row.borrow::<Row>()).as_deref() {
            Some(Row::Album { .. }) => self.select_album(position, false),
            Some(Row::Disc { .. }) => _ = self.selection.unselect_all(),
            _ => {}
        }
    }

    fn mark_albums(&self) {
        if !self.selecting.get() {
            self.held().iter().for_each(|view| self.mark_album(view));
        }
    }

    /// An album looks selected exactly while all its songs are.
    fn mark_album(&self, view: &QueueRow) {
        let position = view.position();
        let is_album = |position| {
            self.row(position).is_some_and(|row| matches!(&*row.borrow::<Row>(), Row::Album { .. }))
        };
        let chosen = position.filter(|&position| is_album(position)).is_some_and(|position| {
            self.album_rows(position).iter().all(|&song| self.selection.is_selected(song))
        });
        // Not on the row around it: asking for a parent while GTK still makes that row destroys it.
        if chosen { view.add_css_class("chosen") } else { view.remove_css_class("chosen") }
    }

    /// What a drag or a menu at this row is about: the selection if the row is part of it.
    fn meant(&self, position: u32) -> Vec<usize> {
        let of = self.places.borrow().get(position as usize).cloned().unwrap_or_default();
        let selected = self.selected();
        if of.clone().all(|index| selected.contains(&index)) { selected } else { of.collect() }
    }

    // Doing.

    fn first_song(&self, position: u32) -> Option<(usize, String)> {
        let index = self.places.borrow().get(position as usize)?.start;
        Some((index, self.ids(&[index]).pop()?))
    }

    fn play(&self, position: u32) {
        if let Some((index, song_id)) = self.first_song(position) {
            self.context.press(Press::Jump { index, song_id });
        }
    }

    /// `song_ids` are those at `indices` when they were chosen. The queue can have changed since (REQ-CON-10).
    fn remove(&self, indices: &[usize], song_ids: Vec<String>) {
        if !indices.is_empty() {
            self.context.press(Press::Edit(Edit::Remove { indices: indices.to_vec(), song_ids }));
        }
    }

    fn move_to(&self, gap: usize, indices: &[usize], song_ids: Vec<String>) {
        if let Some(to) = landing(gap, indices) {
            self.context.press(Press::Edit(Edit::Move { indices: indices.to_vec(), song_ids, to }));
        }
    }

    fn play_next(&self, indices: &[usize], song_ids: Vec<String>) {
        let Some(now) = self.context.state.now().as_ref().map(|now| now.index) else { return };
        // The song that plays stays where it is.
        let others = indices.iter().copied().zip(song_ids).filter(|&(index, _)| index != now);
        let (others, song_ids): (Vec<_>, Vec<_>) = others.unzip();
        self.move_to(now + 1, &others, song_ids);
    }

    fn row_menu(self: &Rc<Self>, context: &Rc<Context>, position: u32) -> Menu {
        let mut menu = Menu::default();
        let indices = self.meant(position);
        let song_ids = self.ids(&indices);
        let with = |then: fn(&Rc<Self>, &[usize], Vec<String>)| {
            let (column, indices, song_ids) = (self.clone(), indices.clone(), song_ids.clone());
            move || then(&column, &indices, song_ids.clone())
        };
        if let Some((index, song_id)) = self.first_song(position) {
            let context = context.clone();
            menu.entry("_Play", move || context.press(Press::Jump { index, song_id: song_id.clone() }));
        }
        menu.entry("Play Ne_xt", with(|column, indices, song_ids| column.play_next(indices, song_ids)));
        menu.line();
        let song = self.ids(&indices).first().and_then(|id| self.songs.borrow().get(id).cloned());
        let is_album =
            self.row(position).is_some_and(|row| matches!(&*row.borrow::<Row>(), Row::Album { .. }));
        if let Some(song) = song {
            let thing = Thing::Song(song);
            for (label, page) in [("Show A_lbum", thing.page()), ("Show _Artist", thing.artist_page())] {
                if let Some(page) = page {
                    let context = context.clone();
                    menu.entry(label, move || context.open(&page));
                }
            }
        }
        menu.line();
        let block = self.places.borrow().get(position as usize).map_or(0, Range::len);
        let label = if is_album && indices.len() == block {
            "_Remove Album from Queue"
        } else {
            "_Remove from Queue"
        };
        menu.entry(label, with(|column, indices, song_ids| column.remove(indices, song_ids)));
        menu
    }

    // Dropping.

    fn accept_drops(self: &Rc<Self>) {
        let actions = gdk::DragAction::COPY | gdk::DragAction::MOVE;
        let target = gtk::DropTarget::new(glib::BoxedAnyObject::static_type(), actions);
        target.set_preload(true);
        let weak = Rc::downgrade(self);
        target.connect_motion(move |target, _, y| {
            let Some(column) = weak.upgrade() else { return gdk::DragAction::empty() };
            let dragged = target.value().and_then(|value| drag::dropped(&value));
            let gap = column.gap_at(y);
            let moves = match &dragged {
                Some(Dragged::Queue { indices, .. }) => landing(gap.0, indices).is_some(),
                _ => true,
            };
            column.draw_line(gap.1.filter(|_| moves));
            match dragged {
                Some(Dragged::Queue { .. }) => gdk::DragAction::MOVE,
                _ => gdk::DragAction::COPY,
            }
        });
        let weak = Rc::downgrade(self);
        target.connect_leave(move |_| _ = weak.upgrade().map(|column| column.draw_line(None)));
        let weak = Rc::downgrade(self);
        target.connect_drop(move |_, value, _, y| {
            let (Some(column), Some(dragged)) = (weak.upgrade(), drag::dropped(value)) else { return false };
            let gap = column.gap_at(y).0;
            column.draw_line(None);
            match dragged {
                Dragged::Queue { indices, song_ids } => column.move_to(gap, &indices, song_ids),
                Dragged::Things(things) => {
                    let place = Place::new(&column.shown.borrow().1, gap);
                    column.context.insert(&things, place);
                }
            }
            true
        });
        self.stack.add_controller(target);
    }

    /// The gap in the queue at this height, with the row its line is drawn at and whether it is under that.
    fn gap_at(&self, y: f64) -> (usize, Option<(QueueRow, bool)>) {
        let end = self.places.borrow().last().map_or(0, |last| last.end);
        let shown = graphene::Point::new(0.0, y as f32);
        let y = self.stack.compute_point(&self.list, &shown).map_or(y, |point| f64::from(point.y()));
        let places = |view: &QueueRow| self.places.borrow().get(view.position()? as usize).cloned();
        // Above the first row is its upper half too.
        if let Some((view, within)) = self.view_at(y.max(0.0)) {
            let Some(places) = places(&view) else { return (end, None) };
            let position = view.position().unwrap_or_default();
            let is_song = self.row(position).is_some_and(|row| row.borrow::<Row>().is_song());
            // The gap after the head of an album is the one before its first song.
            let below = within > f64::from(view.height()) / 2.0;
            let gap = if below && is_song { places.end } else { places.start };
            return (gap, Some((view, below)));
        }
        let last = self.bound().into_iter().max_by_key(QueueRow::position);
        (end, last.map(|view| (view, true)))
    }

    fn draw_line(&self, at: Option<(QueueRow, bool)>) {
        if let Some((view, _)) = self.line.take()
            && let Some(row) = view.upgrade()
        {
            row.remove_css_class("drop-before");
            row.remove_css_class("drop-after");
        }
        if let Some((view, below)) = at {
            view.add_css_class(if below { "drop-after" } else { "drop-before" });
            self.line.replace(Some((view.downgrade(), below)));
        }
    }
}

/// Earlier queues to go back to, a new one, and saving this one. It stands wherever the queue can be reached from.
pub fn queues_button(context: &Rc<Context>) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder().icon_name("segno-queues-symbolic").tooltip_text("Queues").build();
    let weak = Rc::downgrade(context);
    button.set_create_popup_func(move |button| {
        button.set_popover(weak.upgrade().map(|context| queues(&context)).as_ref());
    });
    button
}

fn queues(context: &Rc<Context>) -> gtk::PopoverMenu {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("pick");
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(350)
        .child(&list)
        .build();
    let mut menu = Menu::default();
    menu.custom("queues");
    menu.line();
    let pressed = context.clone();
    menu.command("_New Queue", "new-queue", true, move || pressed.press(Press::New));
    let (saved, has_songs) =
        (context.clone(), context.state.view().queue.as_ref().is_some_and(|queue| !queue.items.is_empty()));
    menu.command("_Save as Playlist…", "save-queue", has_songs, move || save_as_playlist(&saved));
    let popover = gtk::PopoverMenu::from_model(Some(menu.model()));
    menu.serve(&popover);
    popover.add_child(&scroller, "queues");

    let shown = Rc::new(RefCell::new(show_queues(context, &list)));
    let (weak, filled) = (Rc::downgrade(context), shown.clone());
    context.state.on(About::Queues, &list, move |list, _| {
        if let Some(context) = weak.upgrade() {
            filled.replace(show_queues(&context, list));
        }
    });
    let (context, closed) = (context.clone(), popover.downgrade());
    list.connect_row_activated(move |_, row| {
        let index = usize::try_from(row.index()).unwrap_or_default();
        if let Some(queue) = shown.borrow().get(index) {
            context.press(Press::Switch { queue_id: queue.id.clone(), index: None, here: false });
        }
        _ = closed.upgrade().map(|popover| popover.popdown());
    });
    popover
}

/// The device that has the live queue now, else the one that played it last.
fn player(holder: Option<String>, devices: &[Device], queue: &EarlierQueue) -> Option<Writer> {
    let Some(device_id) = holder else { return queue.played_by.clone() };
    let device = devices.iter().find(|device| device.device_id == device_id);
    let device_name = device.map(|device| device.device_name.clone()).unwrap_or_default();
    Some(Writer { device_id, device_name, kind: device.map(|device| device.kind) })
}

/// Gives the queues of the rows.
fn show_queues(context: &Rc<Context>, list: &gtk::ListBox) -> Arc<[EarlierQueue]> {
    let queues = context.state.queues();
    let live = context.state.view().queue.as_ref().map(|queue| queue.id.clone());
    let own = context.state.own_device();
    list.remove_all();
    for queue in queues.iter() {
        let on = live.as_ref() == Some(&queue.id);
        let plays = on && context.state.plays();
        let time = if plays { "now".into() } else { queue.played_at.map(words::ago).unwrap_or_default() };
        let holder = context.state.holder().filter(|_| on);
        let player = player(holder, &context.state.view().devices, queue);
        let device = player.as_ref().and_then(|player| named_device(player, own));
        let name = device.map(|(_, name)| name).unwrap_or_default();
        let label = |text: &str| {
            gtk::Label::builder().label(text).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build()
        };
        let (title, subtitle) = (label(&queue.title), label(&time));
        subtitle.add_css_class("caption");
        subtitle.set_hexpand(true);
        // Of one width, so that the covers of all rows begin at one line.
        let lines = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).build();
        lines.set_valign(gtk::Align::Center);
        lines.set_width_request(150);
        let first = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let playing = on.then(|| context.state.playing());
        if let Some(playing) = &playing {
            let glyph = gtk::Image::new();
            playing.show_in(&glyph);
            first.append(&glyph);
            title.add_css_class("accent");
        }
        title.set_hexpand(true);
        first.append(&title);
        lines.append(&first);
        let second = gtk::Box::builder().spacing(6).css_classes(["dim-label"]).build();
        // The mark before the name may show the same device: its own glyph, or the speaker for this computer.
        let marked = on.then(|| context.state.output().map_or(own.to_owned(), |device| device.device_id));
        let is_marked = player.as_ref().is_some_and(|player| marked.as_ref() == Some(&player.device_id));
        if let Some((glyph, _)) = device.filter(|_| !is_marked) {
            second.append(&gtk::Image::builder().icon_name(glyph).pixel_size(14).build());
        }
        second.append(&subtitle);
        second.set_tooltip_text(Some(name).filter(|name| !name.is_empty()));
        lines.append(&second);
        for label in [&title, &subtitle] {
            label.set_max_width_chars(1);
        }
        let row = gtk::Box::builder().spacing(10).height_request(52).build();
        row.append(&lines);
        row.append(&Strip::new(&context.pictures, queue));
        let row = gtk::ListBoxRow::builder().child(&row).build();
        let playing = playing.as_ref().map(Playing::words).unwrap_or_default();
        // "Playing on Work laptop" has it already.
        let device = if playing.contains(name) { "" } else { name };
        let words = [&queue.title, &time, device, &playing];
        let words = words.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
        row.update_property(&[gtk::accessible::Property::Label(&words)]);
        list.append(&row);
    }
    queues
}

/// Also what a DJ has queued: it is the user's own playlist then.
pub fn save_as_playlist(context: &Rc<Context>) {
    let view = context.state.view();
    let Some(queue) = view.queue.as_ref().filter(|queue| !queue.items.is_empty()) else { return };
    let (queue_id, songs) = (queue.id.clone(), context.state.songs());
    let today = || glib::DateTime::now_local().and_then(|now| now.format("Queue %Y-%m-%d"));
    let name = name_of(queue.items.iter().filter_map(|id| songs.get(id)).map(|song| &**song));
    let name = name.unwrap_or_else(|| today().map(Into::into).unwrap_or_default());
    let entry = adw::EntryRow::builder().title("Name").text(&name).activates_default(true).build();
    let list =
        gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.append(&entry);
    let dialog = adw::AlertDialog::builder().heading("Save as Playlist").extra_child(&list).build();
    dialog.add_responses(&[("cancel", "_Cancel"), ("save", "_Save")]);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");
    dialog.set_response_enabled("save", !name.is_empty());
    let weak = dialog.downgrade();
    entry.connect_changed(move |entry| {
        let filled = !entry.text().trim().is_empty();
        _ = weak.upgrade().map(|dialog| dialog.set_response_enabled("save", filled));
    });
    let (saved, named) = (context.clone(), entry.clone());
    dialog.connect_response(Some("save"), move |_, _| {
        let name = named.text().trim().to_owned();
        let (context, reading) = (saved.clone(), saved.library().save_queue(&name, &queue_id));
        glib::spawn_future_local(async move {
            match reading.await {
                Ok(playlist) => {
                    let toast = adw::Toast::new(&format!("Saved as “{}”", playlist.name));
                    toast.set_use_markup(false);
                    toast.set_button_label(Some("Show"));
                    let shown = context.clone();
                    toast.connect_button_clicked(move |_| shown.open(&Goto::Playlist(playlist.id.clone())));
                    context.toast(toast);
                }
                Err(_) => context.say("The playlist could not be saved"),
            }
        });
    });
    context.dialog(&dialog);
    entry.grab_focus();
    entry.select_region(0, -1);
}

/// The albums in it: "A", "A, B" or "A + 3 more".
fn name_of<'a>(songs: impl Iterator<Item = &'a Song>) -> Option<String> {
    let mut seen = HashSet::new();
    let named = songs.filter(|song| !song.album_name.is_empty());
    let names: Vec<_> = named
        .filter(|song| seen.insert(song.album_id.as_ref().unwrap_or(&song.album_name)))
        .map(|song| song.album_name.as_str())
        .collect();
    match &names[..] {
        [] => None,
        [_] | [_, _] => Some(names.join(", ")),
        [first, others @ ..] => Some(format!("{first} + {} more", others.len())),
    }
}

#[cfg(test)]
mod tests {
    use segno_client::api::Kind;

    use super::*;

    #[test]
    fn a_song_is_found_after_a_change() {
        let now = |old: &str, new: &str, index| {
            let ids = |songs: &str| songs.chars().map(String::from).collect::<Vec<_>>();
            index_now(&ids(old), &ids(new), index)
        };
        // Added in the middle, also a song that is there already.
        assert_eq!([0, 1, 2].map(|index| now("abc", "abbbc", index)), [Some(0), Some(1), Some(4)]);
        // Removed.
        assert_eq!([0, 1, 3].map(|index| now("abcd", "acd", index)), [Some(0), None, Some(2)]);
        // Moved.
        assert_eq!([0, 1, 2, 3].map(|index| now("abcd", "acbd", index)), [Some(0), None, None, Some(3)]);
        assert_eq!(now("abc", "", 1), None);
    }

    #[test]
    fn the_part_that_plays() {
        let run = |albums: &str, now| {
            let ids: Vec<_> = albums.chars().map(|id| (id != '-').then(|| id.to_string())).collect();
            super::run(&ids, now)
        };
        assert_eq!(run("aaabbbb", 4), (3..7, true));
        // Also the single ones before it, but none behind the next album.
        assert_eq!(run("aaab-cddde", 4), (3..6, false));
        assert_eq!(run("aaab-cddde", 9), (9..10, false));
        assert_eq!(run("aaabaaaa", 7), (4..8, true));
        assert_eq!(run("ab", 0), (0..2, false));
        // No such song: the first part.
        assert_eq!(run("abccc", 9), (0..2, false));
        assert_eq!(run("cccab", 9), (0..3, true));
        assert_eq!(run("", 0), (0..0, false));
    }

    #[test]
    fn a_saved_queue_has_the_names_of_its_albums() {
        let name = |albums: &str| {
            let song = |album: char| {
                let song = serde_json::json!({ "id": "so_1", "albumId": album, "albumName": album });
                serde_json::from_value::<Song>(song).unwrap()
            };
            name_of(albums.chars().map(song).collect::<Vec<_>>().iter())
        };
        assert_eq!(name(""), None);
        assert_eq!(name("aaa").as_deref(), Some("a"));
        assert_eq!(name("aabba").as_deref(), Some("a, b"));
        assert_eq!(name("abcda").as_deref(), Some("a + 3 more"));
    }

    #[test]
    fn a_group_lands_where_the_line_is() {
        // Up, down, and apart from each other.
        assert_eq!(landing(1, &[4, 5]), Some(1));
        assert_eq!(landing(8, &[4, 5]), Some(6));
        assert_eq!(landing(5, &[2, 7]), Some(4));
        // It is there already.
        for gap in 4..=6 {
            assert_eq!(landing(gap, &[4, 5]), None);
        }
        // Gathers what stands around the gap.
        assert_eq!(landing(3, &[2, 4]), Some(2));
        assert_eq!(landing(0, &[]), None);
    }

    #[test]
    fn a_queue_that_nobody_has_names_who_played_it_last() {
        let device = |id: &str, kind| Device {
            device_id: id.into(),
            device_name: id.to_uppercase(),
            app_name: String::new(),
            kind,
            online: true,
            is_holder: false,
            can_play: true,
        };
        let devices = [device("own", Kind::Desktop), device("web", Kind::Web)];
        let phone =
            Writer { device_id: "phone".into(), device_name: "Phone".into(), kind: Some(Kind::Phone) };
        let queue = EarlierQueue {
            id: "q".into(),
            title: String::new(),
            artist_name: String::new(),
            cover: None,
            song_count: 1,
            played_at: None,
            played_by: Some(phone),
            albums: Vec::new(),
            resume: 0,
            done: 0,
            finished: false,
        };
        let named = |holder: Option<&str>| {
            let player = player(holder.map(String::from), &devices, &queue);
            player.as_ref().and_then(|player| named_device(player, "own")).map(|(_, name)| name.to_owned())
        };
        assert_eq!(named(None).as_deref(), Some("Phone"));
        assert_eq!(named(Some("own")).as_deref(), Some("This Computer"));
        assert_eq!(named(Some("web")).as_deref(), Some("WEB"));
        // Not one that Segno knows, so nothing is said.
        assert_eq!(named(Some("gone")), None);
    }

    #[test]
    fn discs_have_one_heading_or_none() {
        let headings = |order: &[u32]| {
            let song = |disc: &u32| {
                let title = (*disc == 2).then_some("Live");
                serde_json::from_value(serde_json::json!({"id": "", "disc": disc, "discSubtitle": title}))
            };
            let songs: Result<Vec<Song>, _> = order.iter().map(song).collect();
            let items: Vec<_> = (0..order.len()).map(|at| at.to_string()).collect();
            let songs = items.iter().cloned().zip(songs.unwrap().into_iter().map(Arc::new)).collect();
            let rows = rows(&items, &vec![Some("album".into()); items.len()], &songs, &[]);
            let title = |(row, _)| if let Row::Disc { title, .. } = row { Some(title) } else { None };
            rows.into_iter().filter_map(title).collect::<Vec<_>>()
        };
        assert_eq!(headings(&[1, 1, 2, 2]), ["Disc 1", "Disc 2 · Live"]);
        assert_eq!(headings(&[2, 1, 1]), ["Disc 2 · Live", "Disc 1"]);
        assert!(headings(&[1, 2, 1]).is_empty() && headings(&[1, 1, 1]).is_empty());
    }

    #[test]
    fn a_song_that_is_gone_keeps_its_place() {
        let items = ["a", "b"].map(String::from);
        let gone = ["a".to_owned()];
        let rows = rows(&items, &[None, None], &HashMap::new(), &gone);
        let places: Vec<_> = rows.iter().map(|(_, places)| places.clone()).collect();
        assert_eq!(places, [0..1, 1..2]);
        let says = |at: usize| match &rows[at].0 {
            Row::Single { title, gone, .. } => (title.as_str(), *gone),
            other => panic!("{other:?}"),
        };
        assert_eq!(says(0), ("No Longer in the Library", true));
        assert_eq!(says(1), ("", false), "not read yet");
    }
}
