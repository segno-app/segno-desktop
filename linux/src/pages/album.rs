//! An album: cover, facts, stars and songs (REQ-BRW-04).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gtk::{glib, pango, prelude::*};
use segno_client::{
    api::{Album as AlbumOf, Credit, ResumePoint},
    colour::Showing,
    library::AlbumPage,
    machine::lane::Load,
};

use super::{Content, Frame, play_button, play_button::PlayButton, read};
use crate::{
    context::{Context, Goto},
    state::About,
    thing::Thing,
    widgets::{
        cover::CoverView,
        detail::Detail,
        facts::Facts,
        list::{Lead, Line, List},
        stars::Stars,
    },
    words,
};

pub struct Album {
    context: Rc<Context>,
    id: String,
    frame: Frame,
    detail: Detail,
    play: Rc<PlayButton>,
    stars: Stars,
    artist: gtk::Box,
    summary: gtk::Label,
    facts: Rc<Facts>,
    list: List,
    /// Until all of it is there.
    known: RefCell<Option<Arc<AlbumOf>>>,
    shown: RefCell<Option<Arc<AlbumPage>>>,
}

impl Album {
    pub fn new(context: &Rc<Context>, id: &str) -> Rc<Self> {
        let page = Rc::new_cyclic(|page: &std::rc::Weak<Self>| {
            let play = PlayButton::new(context);
            let stars = Stars::new(context);
            let shuffled = page.clone();
            let shuffle = play_button::shuffle_button(move || {
                let Some(page) = shuffled.upgrade() else { return };
                if let Some(shown) = &*page.shown.borrow() {
                    page.context.shuffle(&shown.songs, &shown.album.name);
                }
            });
            let space = gtk::Box::builder().hexpand(true).build();
            let (list_context, album) = (context.clone(), id.to_owned());
            let list = List::new(context, true, move |line| {
                if let Line::Thing { index, .. } = line {
                    list_context.load(Load::Album(album.clone()), *index, 0);
                }
            });
            let facts = Facts::new(context);
            let buttons = [
                play.widget.upcast_ref(),
                shuffle.upcast_ref(),
                space.upcast_ref(),
                stars.widget.upcast_ref(),
            ];
            let detail = Detail::new(context, &buttons, &facts.widget, &list.widget);
            let artist = gtk::Box::builder().margin_top(2).build();
            let summary = gtk::Label::builder().xalign(0.0).margin_top(6).css_classes(["dim-label"]).build();
            summary.set_ellipsize(pango::EllipsizeMode::End);
            detail.add_words(&artist);
            detail.add_words(&summary);
            detail.follow_width(&facts, &list, Some((&stars, &summary)));
            Self {
                context: context.clone(),
                id: id.to_owned(),
                frame: Frame::new(&detail),
                detail,
                play,
                stars,
                artist,
                summary,
                facts,
                list,
                known: RefCell::default(),
                shown: RefCell::default(),
            }
        });
        let live = Rc::downgrade(&page);
        context
            .state
            .on(About::Live, &page.frame.stack, move |_, _| _ = live.upgrade().map(|page| page.show_songs()));
        // "5 minutes ago" does not stay true.
        let comes = Rc::downgrade(&page);
        page.frame.stack.connect_map(move |_| {
            let Some(page) = comes.upgrade() else { return };
            _ = page.shown.borrow().as_ref().map(|shown| page.show_stopped(&shown.album));
        });
        let ticks = Rc::downgrade(&page);
        glib::timeout_add_seconds_local(60, move || {
            let Some(page) = ticks.upgrade() else { return glib::ControlFlow::Break };
            if let Some(shown) = page.shown.borrow().as_ref().filter(|_| page.frame.stack.is_mapped()) {
                page.show_stopped(&shown.album);
            }
            glib::ControlFlow::Continue
        });
        page
    }

    fn show(&self, shown: Arc<AlbumPage>) {
        self.show_head(&shown.album);
        self.show_facts(&shown.album);
        self.shown.replace(Some(shown));
        self.show_songs();
        self.context.colour_changed();
    }

    /// What every list says about an album already.
    fn show_head(&self, album: &Arc<AlbumOf>) {
        let thing = Thing::Album(album.clone());
        self.detail.show(&thing);
        self.play.show(&thing);
        self.stars.show(&self.context.state, Some((&album.id, album.user_rating)));
        credit(&self.context, &self.artist, &thing);
        self.summary.set_label(&summary(album));
    }

    fn show_facts(&self, album: &AlbumOf) {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        // The year under the title is not said again.
        let edition = album.edition.as_ref().and_then(|edition| edition.year);
        let edition = edition.filter(|year| Some(*year) != album.first_year());
        let facts = vec![
            ("Edition", edition.map(|year| year.to_string()).unwrap_or_default()),
            ("Added", album.created_at.map(words::month_and_year).unwrap_or_default()),
            ("Label", text(&album.record_label)),
            ("Catalogue", text(&album.catalog_number)),
            ("Format", text(&album.audio_format)),
            ("Plays", words::plays(album.play_count, album.last_listened_at)),
        ];
        self.facts.show(&album.genres, facts);
    }

    fn show_songs(&self) {
        if let Some(shown) = &*self.shown.borrow() {
            self.list.show(lines(shown, self.resume(&shown.album), 40));
            self.show_stopped(&shown.album);
        }
    }

    /// While it is playing, or paused in the queue, the queue's place is the newer one.
    fn resume<'a>(&self, album: &'a AlbumOf) -> Option<&'a ResumePoint> {
        album.resume.as_ref().filter(|_| !self.context.state.is_now_album(&album.id))
    }

    fn show_stopped(&self, album: &AlbumOf) {
        self.facts.show_stopped(self.resume(album), self.context.state.own_device());
    }
}

/// "EP · 1987 · CD · Deluxe Edition · 10 songs · 38m", without what Segno does not know.
fn summary(album: &AlbumOf) -> String {
    let kinds = [
        ("live", "Live"),
        ("compilation", "Compilation"),
        ("soundtrack", "Soundtrack"),
        ("anthology", "Anthology"),
        // Of the plain kinds the first one wins, and an album needs no word.
        ("album", ""),
        ("ep", "EP"),
        ("single", "Single"),
    ];
    let kind = kinds.into_iter().find(|(kind, _)| album.release_types.iter().any(|own| own == kind));
    let edition = album.edition.as_ref().and_then(|edition| edition.title.clone());
    let parts = [
        kind.map(|(_, words)| words.to_owned()),
        album.first_year().map(|year| year.to_string()),
        album.media.clone(),
        edition,
        Some(words::songs(album.song_count)),
        Some(words::length(album.duration_ms)),
    ];
    parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The songs, under their discs when there are several.
pub fn lines(page: &AlbumPage, resume: Option<&ResumePoint>, height: i32) -> Vec<Line> {
    let album = &page.album;
    let mut lines = Vec::new();
    let mut disc = None;
    for (index, song) in page.songs.iter().enumerate() {
        if album.discs.len() > 1 && disc != Some(song.disc) {
            disc = Some(song.disc);
            let number = song.disc.unwrap_or(1);
            let about = album.discs.iter().find(|disc| disc.disc == number);
            let title = about.and_then(|disc| disc.title.clone()).filter(|title| !title.is_empty());
            lines.push(Line::Heading {
                text: title.map_or(format!("Disc {number}"), |title| format!("Disc {number} · {title}")),
                note: about.map(|disc| words::length(disc.duration_ms)).unwrap_or_default(),
                large: false,
            });
        }
        let stopped = resume.filter(|resume| resume.song_id == song.id);
        // Only when it says something the page does not say already.
        let other = song.artist_name != album.artist_name && !song.artist_name.is_empty();
        lines.push(Line::Thing {
            thing: Thing::Song(song.clone()),
            lead: Lead::Number(song.track),
            subtitle: if other { song.artist_name.clone() } else { String::new() },
            note: match stopped {
                Some(resume) => words::place_in(resume.position_ms, song.duration_ms),
                None => words::song_length(song.duration_ms),
            },
            stopped: stopped.is_some(),
            index,
            height: if other { height.max(48) } else { height },
        });
    }
    lines
}

/// The names of the credit, those with a page as links.
pub fn credit(context: &Rc<Context>, into: &gtk::Box, thing: &Thing) {
    let (parts, name) = match thing {
        Thing::Album(album) => (&album.credit, &album.artist_name),
        Thing::Song(song) => (&song.credit, &song.artist_name),
        Thing::Artist(_) | Thing::Playlist(_) => return,
    };
    credit_line(context, into, parts, name);
}

/// `name` stands there when there are no `parts`.
pub fn credit_line(context: &Rc<Context>, into: &gtk::Box, parts: &[Credit], name: &str) {
    while let Some(child) = into.first_child() {
        into.remove(&child);
    }
    let label = |text: &str| gtk::Label::builder().label(text).ellipsize(pango::EllipsizeMode::End).build();
    for part in parts {
        let words = label(&part.text);
        words.add_css_class("artist-link");
        let Some(id) = part.artist_id.clone() else {
            words.add_css_class("plain");
            into.append(&words);
            continue;
        };
        let link = gtk::Button::builder().child(&words).css_classes(["flat", "words"]).build();
        let context = context.clone();
        link.connect_clicked(move |_| context.open(&Goto::Artist(id.clone())));
        into.append(&link);
    }
    if parts.is_empty() {
        let words = label(name);
        words.add_css_class("artist-link");
        words.add_css_class("plain");
        into.append(&words);
    }
}

impl Content for Album {
    fn widget(&self) -> gtk::Widget {
        self.frame.stack.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        read(&self, self.context.library().album(&self.id), |page, shown| page.show(shown));
    }

    fn showing(&self) -> Showing {
        let shown = self.shown.borrow().as_ref().map(|shown| shown.album.clone());
        shown.or_else(|| self.known.borrow().clone()).map_or(Showing::Loading, |album| Showing::Own {
            cover: album.cover.clone(),
            palette: album.accent,
        })
    }

    fn expect(&self, thing: &Thing) {
        if let Thing::Album(album) = thing {
            self.show_head(album);
            self.known.replace(Some(album.clone()));
            self.frame.show_content();
        }
    }

    fn cover(&self) -> Option<CoverView> {
        Some(self.detail.cover().clone())
    }
}
