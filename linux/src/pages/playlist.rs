//! A playlist and its songs.

use std::{cell::RefCell, collections::HashSet, rc::Rc, sync::Arc};

use gtk::prelude::*;
use segno_client::{
    api::Playlist as PlaylistOf, colour::Showing, library::PlaylistPage, machine::lane::Load,
};

use super::{Content, Frame, play_button, play_button::PlayButton, read};
use crate::{
    context::Context,
    menu,
    thing::Thing,
    widgets::{
        cover::CoverView,
        detail::Detail,
        list::{Lead, Line, List},
    },
    words,
};

pub struct Playlist {
    context: Rc<Context>,
    id: String,
    frame: Frame,
    detail: Detail,
    play: Rc<PlayButton>,
    summary: gtk::Label,
    comment: gtk::Label,
    shuffle: gtk::Button,
    /// On the user's own only.
    more: gtk::MenuButton,
    /// The songs, or the words that there are none.
    songs: gtk::Stack,
    list: List,
    /// Until all of it is there.
    known: RefCell<Option<Arc<PlaylistOf>>>,
    shown: RefCell<Option<Arc<PlaylistPage>>>,
}

impl Playlist {
    pub fn new(context: &Rc<Context>, id: &str) -> Rc<Self> {
        Rc::new_cyclic(|page: &std::rc::Weak<Self>| {
            let play = PlayButton::new(context);
            let shuffled = page.clone();
            let shuffle = play_button::shuffle_button(move || {
                let Some(page) = shuffled.upgrade() else { return };
                if let Some(shown) = &*page.shown.borrow() {
                    page.context.shuffle(&shown.songs, &shown.playlist.name);
                }
            });
            let more = page.clone();
            let more = menu::button(context, move || more.upgrade()?.known().map(Thing::Playlist));
            more.set_visible(false);
            let (list_context, playlist) = (context.clone(), id.to_owned());
            let list = List::new(context, true, move |line| {
                if let Line::Thing { index, .. } = line {
                    list_context.load(Load::Playlist(playlist.clone()), *index, 0);
                }
            });
            let comment = gtk::Label::builder().xalign(0.0).yalign(0.0).wrap(true).build();
            comment.set_css_classes(&["caption", "dim-label"]);
            let songs = gtk::Stack::new();
            songs.add_named(&list.widget, Some("songs"));
            let nothing = gtk::Label::builder().label("This playlist has no songs yet.").wrap(true).build();
            nothing.set_css_classes(&["dim-label"]);
            nothing.set_xalign(0.0);
            nothing.set_valign(gtk::Align::Start);
            // In line with the words above it.
            nothing.set_margin_start(12);
            songs.add_named(&nothing, Some("nothing"));
            let buttons = [play.widget.upcast_ref(), shuffle.upcast_ref(), more.upcast_ref()];
            let detail = Detail::new(context, &buttons, &comment, &songs);
            let summary = gtk::Label::builder().xalign(0.0).margin_top(8).css_classes(["dim-label"]).build();
            summary.set_ellipsize(gtk::pango::EllipsizeMode::End);
            detail.add_words(&summary);
            Self {
                context: context.clone(),
                id: id.to_owned(),
                frame: Frame::new(&detail),
                detail,
                play,
                summary,
                comment,
                shuffle,
                more,
                songs,
                list,
                known: RefCell::default(),
                shown: RefCell::default(),
            }
        })
    }

    fn show(&self, shown: Arc<PlaylistPage>) {
        let playlist = &shown.playlist;
        let thing = Thing::Playlist(playlist.clone());
        self.show_head(&thing);
        let albums =
            shown.songs.iter().filter_map(|song| song.album_id.as_ref()).collect::<HashSet<_>>().len();
        if albums > 0 {
            self.summary.set_label(&format!("{} · from {}", thing.subtitle(), words::albums(albums)));
        }
        self.comment.set_label(playlist.comment.as_deref().unwrap_or_default());
        let lines = shown.songs.iter().enumerate().map(|(index, song)| song_line(song, index, 52, 40));
        self.list.show(lines.collect());
        self.set_empty(shown.songs.is_empty());
        self.shown.replace(Some(shown));
        self.context.colour_changed();
    }

    fn show_head(&self, thing: &Thing) {
        self.detail.show(thing);
        self.play.show(thing);
        self.summary.set_label(&thing.subtitle());
        self.set_empty(matches!(thing, Thing::Playlist(playlist) if playlist.song_count == 0));
        self.more.set_visible(matches!(thing, Thing::Playlist(playlist) if !playlist.read_only));
    }

    fn known(&self) -> Option<Arc<PlaylistOf>> {
        let shown = self.shown.borrow().as_ref().map(|shown| shown.playlist.clone());
        shown.or_else(|| self.known.borrow().clone())
    }

    fn set_empty(&self, is_empty: bool) {
        self.play.widget.set_sensitive(!is_empty);
        self.shuffle.set_sensitive(!is_empty);
        self.songs.set_visible_child_name(if is_empty { "nothing" } else { "songs" });
    }
}

/// A song among songs of other albums.
pub fn song_line(song: &Arc<segno_client::api::Song>, index: usize, height: i32, cover: i32) -> Line {
    let thing = Thing::Song(song.clone());
    Line::Thing {
        subtitle: thing.subtitle(),
        thing,
        lead: Lead::Cover(cover),
        note: words::song_length(song.duration_ms),
        stopped: false,
        index,
        height,
    }
}

impl Content for Playlist {
    fn widget(&self) -> gtk::Widget {
        self.frame.stack.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        read(&self, self.context.library().playlist(&self.id), |page, shown| page.show(shown));
    }

    fn showing(&self) -> Showing {
        self.known().map_or(Showing::Loading, |playlist| Showing::Own {
            cover: playlist.cover.clone(),
            palette: playlist.accent,
        })
    }

    fn expect(&self, thing: &Thing) {
        if let Thing::Playlist(playlist) = thing {
            self.show_head(thing);
            self.known.replace(Some(playlist.clone()));
            self.frame.show_content();
        }
    }

    fn cover(&self) -> Option<CoverView> {
        Some(self.detail.cover().clone())
    }
}
