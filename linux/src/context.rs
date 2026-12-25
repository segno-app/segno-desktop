//! What everything in the window shares while somebody is signed in.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use segno_client::{
    api::{Album, Playlist, Song},
    client::Client,
    library::{Library, Station},
    machine::{
        edit::{Edit, Place, Songs},
        lane::{ArtistOrder, Load, Press, PressId},
    },
};

use crate::{
    pictures::Pictures,
    settings::{Account, Settings},
    state::{About, State},
    theme::Theme,
    thing::Thing,
    widgets::cover::CoverView,
    window::Window,
};

pub struct Context {
    pub client: Client,
    pub account: Account,
    pub settings: Settings,
    pub pictures: Rc<Pictures>,
    pub state: State,
    pub window: glib::WeakRef<Window>,
    pub theme: Rc<Theme>,
    /// The DJs, as they were read last. Their names are Segno's.
    pub stations: RefCell<Vec<Station>>,
    /// Once for each unknown DJ.
    pub stations_asked: Cell<bool>,
    pub disliked: RefCell<Option<Disliked>>,
    pub skips: Skips,
    /// Playlists that were deleted here, by their ids.
    pub deleted: RefCell<HashSet<String>>,
}

/// So long Dislike is lit after the press.
const LIT: Duration = Duration::from_millis(600);

/// Skip Album and Dislike.
#[derive(Default)]
pub struct Skips {
    /// The press that the core has not said the result of yet (REQ-CON-14).
    open: Cell<Option<PressId>>,
    /// The dislike whose button is lit.
    lit: Cell<Option<PressId>>,
}

/// A dislike that Segno has not answered yet.
#[derive(Debug, Clone)]
pub struct Disliked {
    station: String,
    album_id: String,
    album_name: String,
}

/// A page to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goto {
    Album(String),
    Artist(String),
    Playlist(String),
}

impl Context {
    pub fn library(&self) -> &Library {
        self.client.library()
    }

    pub fn press(&self, press: Press) {
        self.client.press(press);
    }

    pub fn open(&self, page: &Goto) {
        if matches!(page, Goto::Playlist(id) if self.is_deleted(id)) {
            return self.say("The playlist was deleted");
        }
        self.window.upgrade().inspect(|window| window.open(page));
    }

    /// The page of `thing`, to which its cover travels from the place where it was pressed.
    pub fn open_from(&self, thing: &Thing, origin: &CoverView) {
        let shell = self.window.upgrade().and_then(|window| window.shell());
        shell.inspect(|shell| shell.open_from(thing, origin));
    }

    /// The page in front knows its own colour now, or has another one.
    pub fn colour_changed(&self) {
        self.window.upgrade().and_then(|window| window.shell()).inspect(|shell| shell.colour_changed());
    }

    pub fn toast(&self, toast: adw::Toast) {
        self.window.upgrade().inspect(|window| window.toast(toast));
    }

    pub fn say(&self, text: &str) {
        self.window.upgrade().inspect(|window| window.say(text));
    }

    pub fn dialog(&self, dialog: &impl IsA<adw::Dialog>) {
        adw::prelude::AdwDialogExt::present(dialog, self.window.upgrade().as_ref());
    }

    /// Segno can't bring a playlist back.
    pub fn ask_to_delete(self: &Rc<Self>, playlist: &Arc<Playlist>) {
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Delete “{}”?", playlist.name))
            .body("The playlist disappears on all your devices. Its songs stay in the library.")
            .default_response("cancel")
            .close_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        let (context, id, version) = (self.clone(), playlist.id.clone(), playlist.version);
        dialog.connect_response(Some("delete"), move |_, _| {
            let (context, id) = (context.clone(), id.clone());
            glib::spawn_future_local(async move {
                let answer = context.library().delete_playlist(&id, version).await;
                let shell = context.window.upgrade().and_then(|window| window.shell());
                match answer {
                    Ok(true) => {
                        context.deleted.borrow_mut().insert(id.clone());
                        shell.inspect(|shell| shell.leave(&Goto::Playlist(id)));
                    }
                    Ok(false) => {
                        // The next try is about what the user sees then.
                        shell.inspect(|shell| shell.read_again());
                        context.say("The playlist has changed. Try again.");
                    }
                    Err(_) => {
                        // Perhaps only the answer was lost. Then this shows it.
                        shell.inspect(|shell| shell.read_again());
                        context.say("The playlist could not be deleted");
                    }
                }
            });
        });
        self.dialog(&dialog);
    }

    /// A queue keeps the name and the id of a playlist that was deleted here.
    pub fn is_deleted(&self, playlist_id: &str) -> bool {
        self.deleted.borrow().contains(playlist_id)
    }

    /// Pause while it plays, Play otherwise: the one button for both.
    pub fn play_or_pause(&self) {
        self.press(if self.state.plays() { Press::Pause } else { Press::Play });
    }

    /// The ▶ of a thing: an unfinished album goes on where it was left, and what is on already keeps its place.
    pub fn play(&self, thing: &Thing) {
        if matches!(thing, Thing::Album(_) | Thing::Playlist(_)) && thing.is_now(&self.state) {
            if !self.state.plays() {
                self.press(Press::Play);
            }
            return;
        }
        let what = match thing {
            Thing::Album(album) => return self.play_album(album),
            Thing::Artist(artist) => {
                let (id, order) = (artist.id.clone(), ArtistOrder::Discography);
                Load::Artist { id, order, shuffle: false }
            }
            Thing::Playlist(playlist) => Load::Playlist(playlist.id.clone()),
            Thing::Song(song) => Load::Songs { ids: vec![song.id.clone()], name: None },
        };
        self.load(what, 0, 0);
    }

    fn play_album(&self, album: &Album) {
        let place = album.resume.as_ref().map_or((0, 0), |resume| (resume.index, resume.position_ms));
        self.load(Load::Album(album.id.clone()), place.0, place.1);
    }

    /// Also while its first song plays (REQ-BRW-04).
    pub fn play_from_start(&self, thing: &Thing) {
        match thing {
            Thing::Album(album) => self.load(Load::Album(album.id.clone()), 0, 0),
            Thing::Playlist(playlist) => self.load(Load::Playlist(playlist.id.clone()), 0, 0),
            Thing::Artist(_) | Thing::Song(_) => self.play(thing),
        }
    }

    pub fn load(&self, what: Load, index: usize, position_ms: u64) {
        self.press(Press::Load { what, index, position_ms });
    }

    /// The songs in any order. The queue is not in shuffle mode then: it has an order of its own.
    pub fn shuffle(&self, songs: &[Arc<Song>], name: &str) {
        let mut ids: Vec<_> = songs.iter().map(|song| song.id.clone()).collect();
        for last in (1..ids.len()).rev() {
            ids.swap(last, glib::random_int_range(0, last as i32 + 1) as usize);
        }
        // Segno takes at most so many characters.
        let name = name.chars().take(100).collect();
        self.load(Load::Songs { ids, name: Some(name) }, 0, 0);
    }

    /// Appends, or plays next.
    pub fn enqueue(&self, thing: &Thing, next: bool) {
        let songs = songs_of(thing);
        self.press(Press::Edit(if next { Edit::PlayNext(songs) } else { Edit::Append(songs) }));
    }

    /// Into the gap the user dropped it at.
    pub fn insert(&self, things: &[Thing], place: Place) {
        let songs = match things {
            [thing] => songs_of(thing),
            // Only songs are dragged together.
            _ => Songs::Ids(things.iter().map(|thing| thing.id().to_owned()).collect()),
        };
        self.press(Press::Edit(Edit::Insert { songs, place }));
    }

    // The DJ.

    pub fn remember_stations(&self, stations: &[Station]) {
        if *self.stations.borrow() != stations {
            self.stations.replace(stations.to_vec());
            // Their names stand in several places.
            self.state.tell(About::Live);
        }
    }

    /// A DJ whose name is not known yet may have been started on another device.
    pub fn learn_stations(self: &Rc<Self>) {
        let is_unknown = self.state.is_dj() && self.station_name().is_none();
        if self.stations_asked.replace(is_unknown) || !is_unknown {
            return;
        }
        self.read_stations();
    }

    /// Ahead of time, so that their menu opens filled.
    pub fn read_stations(self: &Rc<Self>) {
        let (context, reading) = (self.clone(), self.library().stations());
        glib::spawn_future_local(async move {
            if let Ok(stations) = reading.await {
                context.remember_stations(&stations);
            }
        });
    }

    /// The name of the DJ whose queue is live.
    pub fn station_name(&self) -> Option<String> {
        let id = self.state.station()?;
        self.stations.borrow().iter().find(|station| station.id == id).map(|station| station.name.clone())
    }

    /// Not again before Segno has skipped the one before: it would skip the next album too.
    pub fn can_skip_album(&self) -> bool {
        self.state.is_dj() && self.state.now().is_some() && self.skips.open.get().is_none()
    }

    /// Dislike was pressed just now.
    pub fn shows_dislike(&self) -> bool {
        self.skips.lit.get().is_some()
    }

    pub fn skip_album(&self) {
        if self.can_skip_album() {
            self.skips.open.set(Some(self.client.press(Press::SkipAlbum)));
            self.state.tell(About::Live);
        }
    }

    /// The core has said what became of a press. Both buttons can be pressed again, whatever it was: the live view shows
    /// what is true, and a notice has said why it failed.
    pub fn pressed(&self, id: PressId) {
        if self.skips.open.get() == Some(id) {
            self.skips.open.take();
            self.disliked.take();
            self.state.tell(About::Live);
        }
    }

    /// The album that plays never plays on this DJ again.
    pub fn dislike(self: &Rc<Self>) {
        if !self.can_skip_album() {
            return;
        }
        let now = self.state.now().clone();
        let (Some(station), Some(now)) = (self.state.station(), now) else { return };
        let Some(album_id) = now.album_id else { return };
        let album_name = now.album_name;
        self.disliked.replace(Some(Disliked { station, album_id: album_id.clone(), album_name }));
        let press = self.client.press(Press::Dislike { album_id: Some(album_id) });
        self.skips.open.set(Some(press));
        self.skips.lit.set(Some(press));
        self.state.tell(About::Live);
        let context = Rc::downgrade(self);
        glib::timeout_add_local_once(LIT, move || {
            let Some(context) = context.upgrade() else { return };
            if context.skips.lit.get() == Some(press) {
                context.skips.lit.take();
                context.state.tell(About::Live);
            }
        });
    }

    /// Says that Segno took it, and offers to take it back (REQ-QUE-07).
    pub fn confirm_dislike(self: &Rc<Self>, album_id: &str) {
        let asked = self.disliked.borrow_mut().take_if(|disliked| disliked.album_id == album_id);
        let Some(disliked) = asked else { return };
        let name = self.station_name().unwrap_or_else(|| "this DJ".into());
        let toast = adw::Toast::new(&format!("“{}” will not play on {name} again", disliked.album_name));
        toast.set_use_markup(false);
        toast.set_button_label(Some("Undo"));
        toast.set_timeout(8);
        let context = self.clone();
        toast.connect_button_clicked(move |_| {
            let (context, undo) =
                (context.clone(), context.library().undo_dislike(&disliked.station, &disliked.album_id));
            glib::spawn_future_local(async move {
                context.say(if undo.await.is_ok() {
                    "It may play there again"
                } else {
                    "Segno did not answer"
                });
            });
        });
        self.toast(toast);
    }

    /// The volume is this computer's only, so while another device plays there is none to change.
    pub fn has_volume(&self) -> bool {
        self.state.output().is_none()
    }

    pub fn change_volume(&self, by: f64) {
        if !self.has_volume() {
            return;
        }
        let (level, muted) = self.state.volume();
        let from = if muted { 0.0 } else { level };
        self.client.volume((from + by).clamp(0.0, 1.0), false);
    }
}

/// What goes into the queue for a thing. The core reads the songs, and keeps the order of what is added (REQ-CON-13).
fn songs_of(thing: &Thing) -> Songs {
    match thing {
        Thing::Album(album) => Songs::Album(album.id.clone()),
        Thing::Playlist(playlist) => Songs::Playlist(playlist.id.clone()),
        Thing::Artist(artist) => {
            Songs::Artist { id: artist.id.clone(), order: ArtistOrder::Discography, shuffle: false }
        }
        Thing::Song(song) => Songs::Ids(vec![song.id.clone()]),
    }
}
