//! An artist with the discography in sections (REQ-BRW-05).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gtk::prelude::*;
use segno_client::{
    api::Artist as ArtistOf,
    colour::Showing,
    library::{ArtistPage, Section},
    machine::lane::ArtistOrder,
};

use super::{Content, Frame, play_button, play_button::PlayButton, read};
use crate::{
    context::Context,
    menu,
    state::{About, State},
    thing::Thing,
    widgets::{
        cover::CoverView,
        detail::Detail,
        facts::Facts,
        list::{Lead, Line, List},
    },
    words,
};

pub struct Artist {
    context: Rc<Context>,
    id: String,
    frame: Frame,
    detail: Detail,
    play: Rc<PlayButton>,
    facts: Rc<Facts>,
    list: List,
    /// Until all of it is there.
    known: RefCell<Option<Arc<ArtistOf>>>,
    shown: RefCell<Option<Arc<ArtistPage>>>,
}

impl Artist {
    pub fn new(context: &Rc<Context>, id: &str) -> Rc<Self> {
        let page = Rc::new_cyclic(|page: &std::rc::Weak<Self>| {
            let play = PlayButton::new(context);
            let shuffled = page.clone();
            let shuffle = play_button::shuffle_button(move || {
                let Some(page) = shuffled.upgrade() else { return };
                if let Some(shown) = &*page.shown.borrow() {
                    let artist = Thing::Artist(shown.artist.clone());
                    menu::artist_load(&page.context, &artist, ArtistOrder::Discography, true);
                }
            });
            let order = gtk::Button::builder().css_classes(["flat"]).valign(gtk::Align::Center).build();
            say_order(&order, !context.settings.get().newest_first);
            let turned = page.clone();
            order.connect_clicked(move |order| {
                let Some(page) = turned.upgrade() else { return };
                page.context.settings.change(|values| values.newest_first = !values.newest_first);
                say_order(order, !page.context.settings.get().newest_first);
                page.arrange();
            });
            let list = List::new(context, false, |_| {});
            let facts = Facts::new(context);
            let detail = Detail::new(
                context,
                &[play.widget.upcast_ref(), shuffle.upcast_ref(), order.upcast_ref()],
                &facts.widget,
                &list.widget,
            );
            detail.follow_width(&facts, &list, None);
            Self {
                context: context.clone(),
                id: id.to_owned(),
                frame: Frame::new(&detail),
                detail,
                play,
                facts,
                list,
                known: RefCell::default(),
                shown: RefCell::default(),
            }
        });
        let changed = Rc::downgrade(&page);
        let arrange = move |_: &gtk::Stack, _: &State| _ = changed.upgrade().map(|page| page.arrange());
        context.state.on(About::Settings, &page.frame.stack, arrange);
        page
    }

    fn show(&self, shown: Arc<ArtistPage>) {
        let artist = &shown.artist;
        let thing = Thing::Artist(artist.clone());
        self.show_head(&thing);
        let plays = if artist.play_count > 0 { artist.play_count.to_string() } else { String::new() };
        let rating = artist.mean_rating.filter(|rating| *rating > 0.0);
        let facts = vec![
            ("Songs", artist.song_count.to_string()),
            ("Plays", plays),
            ("Rating", rating.map(|rating| format!("★ {rating:.1}")).unwrap_or_default()),
        ];
        self.facts.show(&artist.genres, facts);

        self.shown.replace(Some(shown));
        self.arrange();
        self.context.colour_changed();
    }

    fn show_head(&self, thing: &Thing) {
        self.detail.show(thing);
        self.play.show(thing);
    }

    /// The sections, each in the chosen order, or one list by year. Segno's own order is the oldest first.
    fn arrange(&self) {
        let shown = self.shown.borrow();
        let Some(shown) = &*shown else { return };
        let mut albums: Vec<_> = shown.albums.iter().map(|album| (Section::of(album), album)).collect();
        let groups = self.context.settings.get().group_by_type;
        if !groups {
            // `appears_on` stands among the others then.
            albums.sort_by_key(|(_, album)| album.first_year());
        }
        if self.context.settings.get().newest_first {
            albums.reverse();
        }
        if groups {
            albums.sort_by_key(|(section, _)| *section);
        }
        let heading = |text: &str, count| Line::Heading {
            text: format!("{text}  {count}"),
            note: String::new(),
            large: true,
        };
        let mut lines = Vec::new();
        if !groups && !albums.is_empty() {
            lines.push(heading("Releases", albums.len()));
        }
        let mut last = None;
        for (index, (section, album)) in albums.iter().enumerate() {
            if groups && last != Some(*section) {
                last = Some(*section);
                let count = albums.iter().filter(|(other, _)| other == section).count();
                lines.push(heading(words::section(*section).0, count));
            }
            let mut about = vec![words::length(album.duration_ms)];
            if *section == Section::AppearsOn {
                about.insert(0, album.artist_name.clone());
            }
            // Where no heading says it.
            about.extend(words::section(*section).1.filter(|_| !groups).map(String::from));
            lines.push(Line::Thing {
                thing: Thing::Album((*album).clone()),
                lead: Lead::Year(album.first_year()),
                subtitle: about.join(" · "),
                note: String::new(),
                stopped: false,
                index,
                height: 80,
            });
        }
        self.list.show(lines);
    }
}

fn say_order(button: &gtk::Button, oldest_first: bool) {
    let (icon, words) = if oldest_first {
        ("view-sort-ascending-symbolic", "Oldest First")
    } else {
        ("view-sort-descending-symbolic", "Newest First")
    };
    button.set_icon_name(icon);
    button.set_tooltip_text(Some(words));
}

impl Content for Artist {
    fn widget(&self) -> gtk::Widget {
        self.frame.stack.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        read(&self, self.context.library().artist(&self.id), |page, shown| page.show(shown));
    }

    fn showing(&self) -> Showing {
        let shown = self.shown.borrow().as_ref().map(|shown| shown.artist.clone());
        shown.or_else(|| self.known.borrow().clone()).map_or(Showing::Loading, |artist| Showing::Own {
            cover: artist.cover.clone(),
            palette: artist.accent,
        })
    }

    fn expect(&self, thing: &Thing) {
        if let Thing::Artist(artist) = thing {
            self.show_head(thing);
            self.known.replace(Some(artist.clone()));
            self.frame.show_content();
        }
    }

    fn cover(&self) -> Option<CoverView> {
        Some(self.detail.cover().clone())
    }
}
