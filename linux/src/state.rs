//! What the core last said, for every widget that shows it. Widgets listen with `on`, which ends with the widget.

use std::{
    cell::{Cell, OnceCell, Ref, RefCell},
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use gtk::{
    glib::{self, subclass::Signal},
    prelude::*,
    subclass::prelude::*,
};
use segno_client::{
    api::{Album, Cover, Device, LiveView, Queue, QueueState, Song},
    client::Update,
    library::{EarlierQueue, Versions},
    machine::{Facts, holder::Here, link::Connection, live::Anchor},
};

use crate::{playing::Playing, words};

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum About {
    /// Queue, song, place, state or device.
    Live,
    /// The stars of some album.
    Ratings,
    /// Or whether the versions of the app and Segno fit together.
    Connection,
    Volume,
    /// The list of earlier queues.
    Queues,
    /// Preferences that change what a page shows.
    Settings,
}

impl About {
    fn name(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Ratings => "ratings",
            Self::Connection => "connection",
            Self::Volume => "volume",
            Self::Queues => "queues",
            Self::Settings => "settings",
        }
    }
}

/// The song at the queue's place, whichever device plays it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Now {
    /// Its row in the list. `None`: it plays here and is not in that list (REQ-CON-01).
    pub index: Option<usize>,
    pub song_id: String,
    pub title: String,
    pub artist_name: String,
    pub artist_id: Option<String>,
    pub album_id: Option<String>,
    pub album_name: String,
    pub cover: Option<Cover>,
    pub duration_ms: u64,
    /// As the queue's view has it. `State::rating` is newer.
    pub album_rating: u8,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct State {
        pub own_device: OnceCell<String>,
        pub view: RefCell<Arc<LiveView>>,
        pub place: RefCell<Option<Anchor>>,
        pub here: RefCell<Option<Here>>,
        pub facts: RefCell<Facts>,
        pub songs: RefCell<Arc<HashMap<String, Arc<Song>>>>,
        pub missing: RefCell<Arc<[String]>>,
        pub now: RefCell<Option<Now>>,
        pub ratings: RefCell<HashMap<String, u8>>,
        pub connection: Cell<Option<Connection>>,
        pub versions: Cell<Versions>,
        pub volume: Cell<(f64, bool)>,
        pub queues: RefCell<Arc<[EarlierQueue]>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for State {
        const NAME: &'static str = "SegnoState";
        type Type = super::State;
    }

    impl ObjectImpl for State {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            let all = [
                About::Live,
                About::Ratings,
                About::Connection,
                About::Volume,
                About::Queues,
                About::Settings,
            ];
            SIGNALS.get_or_init(|| all.map(|about| Signal::builder(about.name()).build()).into())
        }
    }
}

glib::wrapper! {
    pub struct State(ObjectSubclass<imp::State>);
}

impl State {
    /// `own_device` is this computer in Segno's device lists.
    pub fn new(own_device: &str) -> Self {
        let state: Self = glib::Object::new();
        let _ = state.imp().own_device.set(own_device.into());
        state
    }

    pub fn own_device(&self) -> &str {
        self.imp().own_device.get().map_or("", String::as_str)
    }

    /// Calls `then` after every such change, as long as `widget` lives.
    pub fn on<W: IsA<glib::Object>>(&self, about: About, widget: &W, then: impl Fn(&W, &Self) + 'static) {
        let weak = widget.downgrade();
        let handler = self.connect_local(about.name(), false, move |arguments| {
            let state = arguments[0].get::<Self>().ok()?;
            then(&weak.upgrade()?, &state);
            None
        });
        let (state, handler) = (self.downgrade(), Cell::new(Some(handler)));
        widget.add_weak_ref_notify_local(move || {
            if let (Some(state), Some(handler)) = (state.upgrade(), handler.take()) {
                state.disconnect(handler);
            }
        });
    }

    /// Takes over what the core says about playing. Everything else is given back.
    pub fn take(&self, update: Update) -> Option<Update> {
        let imp = self.imp();
        let about = match update {
            Update::Live { view, place, here, facts } => {
                imp.facts.replace(facts);
                imp.view.replace(view);
                imp.place.replace(place);
                imp.here.replace(here);
                self.follow();
                About::Live
            }
            Update::Songs { songs, missing } => {
                imp.songs.replace(songs);
                imp.missing.replace(missing);
                self.follow();
                About::Live
            }
            Update::Rated { album_id, rating } => {
                imp.ratings.borrow_mut().insert(album_id, rating);
                About::Ratings
            }
            Update::Connection(connection) => {
                if connection == Connection::Online {
                    // What happened meanwhile comes with the pages that are read again now.
                    imp.ratings.borrow_mut().clear();
                }
                imp.connection.set(Some(connection));
                About::Connection
            }
            Update::Versions(versions) => {
                imp.versions.set(versions);
                About::Connection
            }
            Update::Volume { level, muted } => {
                imp.volume.set((level, muted));
                About::Volume
            }
            Update::Queues(queues) => {
                imp.queues.replace(queues);
                About::Queues
            }
            other => return Some(other),
        };
        self.tell(about);
        None
    }

    pub fn tell(&self, about: About) {
        self.emit_by_name::<()>(about.name(), &[]);
    }

    fn follow(&self) {
        let imp = self.imp();
        let (view, songs) = (imp.view.borrow().clone(), imp.songs.borrow().clone());
        let shown = view.queue.as_ref().and_then(|queue| {
            let now = queue.now.as_ref()?;
            Some(Now {
                index: Some(queue.current_index),
                song_id: now.song_id.clone(),
                title: now.title.clone(),
                artist_name: now.artist_name.clone(),
                artist_id: now.artist_id.clone(),
                album_id: now.album_id.clone(),
                album_name: now.album_name.clone(),
                cover: now.cover.clone(),
                duration_ms: now.duration_ms,
                album_rating: now.album_rating,
            })
        });
        // This computer is ahead of Segno's view while it changes the song.
        let here = imp.here.borrow().as_ref().and_then(|here| {
            if let Some(now) = shown.as_ref().filter(|now| now.song_id == here.song_id) {
                return Some(Now { index: here.index, ..now.clone() });
            }
            let song = songs.get(&here.song_id)?;
            Some(Now {
                index: here.index,
                song_id: song.id.clone(),
                title: song.title.clone(),
                artist_name: song.artist_name.clone(),
                artist_id: song.credit.iter().find_map(|credit| credit.artist_id.clone()),
                album_id: song.album_id.clone(),
                album_name: song.album_name.clone(),
                cover: song.cover.clone(),
                duration_ms: song.duration_ms,
                album_rating: 0,
            })
        });
        imp.now.replace(here.or(shown));
    }

    pub fn view(&self) -> Arc<LiveView> {
        self.imp().view.borrow().clone()
    }

    /// Songs of the queue that are gone from the library.
    pub fn missing(&self) -> Arc<[String]> {
        self.imp().missing.borrow().clone()
    }

    pub fn songs(&self) -> Arc<HashMap<String, Arc<Song>>> {
        self.imp().songs.borrow().clone()
    }

    pub fn now(&self) -> Ref<'_, Option<Now>> {
        self.imp().now.borrow()
    }

    /// Where the music is in the list: the song's row, or Segno's place while the song has none.
    pub fn stands_at(&self) -> Option<usize> {
        let row = self.now().as_ref()?.index;
        row.or_else(|| self.imp().view.borrow().queue.as_ref().map(|queue| queue.current_index))
    }

    pub fn place(&self) -> Option<Anchor> {
        let here = self.imp().here.borrow().as_ref().map(|here| here.place);
        here.or(*self.imp().place.borrow())
    }

    pub fn plays_here(&self) -> bool {
        self.imp().here.borrow().as_ref().is_some_and(|here| here.playing)
    }

    /// Here or anywhere.
    pub fn plays(&self) -> bool {
        let playing = |queue: &Queue| queue.state == QueueState::Playing;
        // What this computer does is newer than what Segno says of it.
        let here = self.imp().here.borrow().as_ref().map(|here| here.playing);
        here.unwrap_or_else(|| self.view().queue.as_ref().is_some_and(playing))
    }

    /// Where the current song stands while it is paused. At its very beginning there is nothing to say, and neither is
    /// there after the last song of a queue, which keeps its place at the end.
    pub fn paused_at(&self) -> Option<u64> {
        let is_over = self.view().queue.as_ref().is_some_and(|queue| queue.finished);
        if is_over && self.imp().here.borrow().is_none() {
            return None;
        }
        let place = self.place().filter(|place| !self.plays() && !place.running)?;
        Some(place.position(place.at)).filter(|at| *at >= 1_000)
    }

    /// The device the music comes from, or came from last, when it is another one than this computer.
    pub fn output(&self) -> Option<Device> {
        if self.imp().here.borrow().is_some() {
            return None;
        }
        let view = self.view();
        let id = self.holder().or_else(|| view.play_target.as_ref()?.device_id.clone())?;
        view.devices.iter().find(|device| device.device_id == id && id != self.own_device()).cloned()
    }

    /// The id of the device that has the music now, playing or paused. Nobody has it after a while.
    pub fn holder(&self) -> Option<String> {
        if self.imp().here.borrow().is_some() {
            return Some(self.own_device().to_owned());
        }
        self.view().queue.as_ref().and_then(|queue| Some(queue.lease.as_ref()?.device_id.clone()))
    }

    /// What is said about the song, album, artist or playlist that is the current one.
    pub fn playing(&self) -> Playing {
        let plays = self.plays();
        match self.output() {
            Some(device) => Playing::There {
                kind: device.kind,
                device: device.device_name,
                plays: plays && device.online,
                online: device.online,
            },
            None => Playing::Here { plays },
        }
    }

    /// The last one played comes first.
    pub fn queues(&self) -> Arc<[EarlierQueue]> {
        self.imp().queues.borrow().clone()
    }

    /// Why nothing plays, when another device was lost while it played (REQ-CON-09).
    pub fn lost(&self) -> Option<String> {
        if self.imp().here.borrow().is_some() {
            return None;
        }
        let (view, facts) = (self.view(), self.imp().facts.borrow());
        let last = facts.lost.as_ref()?;
        Some(words::lost(&last.device_name, last.online, view.queue.as_ref()?.position_ms_at))
    }

    /// At the end of the queue it would only be refused.
    pub fn can_go_next(&self) -> bool {
        self.imp().facts.borrow().can_go_next
    }

    /// Previous and the seek bar.
    pub fn can_go_back(&self) -> bool {
        self.imp().facts.borrow().can_go_back
    }

    pub fn station(&self) -> Option<String> {
        self.view().queue.as_ref()?.station.clone()
    }

    pub fn is_now_album(&self, id: &str) -> bool {
        self.now().as_ref().is_some_and(|now| now.album_id.as_deref() == Some(id))
    }

    pub fn is_now_artist(&self, id: &str) -> bool {
        self.now().as_ref().is_some_and(|now| now.artist_id.as_deref() == Some(id))
    }

    pub fn is_now_playlist(&self, id: &str) -> bool {
        self.view().queue.as_ref().is_some_and(|queue| queue.playlist_id.as_deref() == Some(id))
    }

    /// Dislike and Skip Album stand in the places of Shuffle and Repeat then (REQ-QUE-07).
    pub fn is_dj(&self) -> bool {
        self.station().is_some()
    }

    pub fn rating(&self, album: &Album) -> u8 {
        self.rating_of(&album.id, album.user_rating)
    }

    /// `read` is what a page or the view has. A press or another device may have changed it since.
    pub fn rating_of(&self, album_id: &str, read: u8) -> u8 {
        self.imp().ratings.borrow().get(album_id).copied().unwrap_or(read)
    }

    pub fn connection(&self) -> Option<Connection> {
        self.imp().connection.get()
    }

    pub fn versions(&self) -> Versions {
        self.imp().versions.get()
    }

    pub fn volume(&self) -> (f64, bool) {
        self.imp().volume.get()
    }
}
