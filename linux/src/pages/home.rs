//! Home: what was played last, what is new, what is best, and the playlists (REQ-BRW-02).

use std::{cell::RefCell, rc::Rc};

use gtk::prelude::*;
use segno_client::library::AlbumOrder;

use super::{Content, Frame, read};
use crate::{
    context::Context,
    state::{About, State},
    thing::Thing,
    widgets::{
        shelf::Shelf,
        sides::Sides,
        tile::{Look, Tile},
        tiles::Shape,
        wall::{self, Wall},
    },
};

const RECENT: Shape = Shape { target: 84, gap: wall::GAP, row_gap: wall::GAP, rows: 2, columns: 0 };
const NEW: Shape = Shape { target: 148, gap: 24, row_gap: 0, rows: 1, columns: 0 };
const BEST: Shape = Shape { target: 104, gap: 18, row_gap: 18, rows: 2, columns: 0 };
const PLAYLISTS: Shape = Shape { target: 380, gap: 24, row_gap: 4, rows: 3, columns: 0 };

pub struct Home {
    context: Rc<Context>,
    frame: Frame,
    hero: Tile,
    top: Wall,
    recent: Shelf,
    new: Shelf,
    best: Shelf,
    playlists: Shelf,
    played: RefCell<Vec<Thing>>,
}

impl Home {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let hero = Tile::new(context, Look::Large);
        let recent = Shelf::new(context, "Recently Played", Look::Bare { best_new: false }, RECENT);
        recent.readout.iter().for_each(|readout| readout.follow(&hero));
        // Two rows end where the large cover does. One stands right below the heading.
        recent.tiles.set_valign(gtk::Align::Start);
        recent.tiles.set_vexpand(true);
        let new = Shelf::new(context, "New in Library", Look::Below { year: false }, NEW);
        new.tiles.set_narrow(Shape { target: 124, gap: 16, ..NEW });
        let best = Shelf::new(context, "Best New", Look::Bare { best_new: true }, BEST);
        let playlists =
            Shelf::new(context, "Playlists", Look::Beside { cover: 50, counted: false }, PLAYLISTS);
        playlists.widget.set_spacing(4);

        let top = Wall::new(&hero, &recent.widget, &recent.tiles);
        let all = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(20).build();
        all.set_margin_top(10);
        all.set_margin_bottom(24);
        for part in [
            top.upcast_ref::<gtk::Widget>(),
            new.widget.upcast_ref(),
            best.widget.upcast_ref(),
            playlists.widget.upcast_ref(),
        ] {
            all.append(part);
        }
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&Sides::new(&all))
            .build();
        let frame = Frame::new(&scroller);
        let played = RefCell::default();
        let home = Rc::new(Self {
            context: context.clone(),
            frame,
            hero,
            top,
            recent,
            new,
            best,
            playlists,
            played,
        });
        let shown = Rc::downgrade(&home);
        context.state.on(About::Live, &home.frame.stack, move |_, _| {
            _ = shown.upgrade().map(|home| home.show_played())
        });
        home
    }

    /// Without the album that is playing: the player bar shows that.
    fn show_played(&self) {
        let state: &State = &self.context.state;
        let played = self.played.borrow();
        let others: Vec<_> = played.iter().filter(|thing| !thing.is_now(state)).cloned().collect();
        self.top.set_visible(!others.is_empty());
        if let Some(first) = others.first() {
            self.hero.set(first);
            // Without the shelf there is no line for its name.
            self.hero.name_in_tooltip(others.len() == 1);
        }
        self.recent.show(&others);
    }
}

impl Content for Home {
    fn widget(&self) -> gtk::Widget {
        self.frame.stack.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        let library = self.context.library();
        let played = library.first_albums(AlbumOrder::Played, 60);
        let new = library.first_albums(AlbumOrder::Added, 40);
        let best = library.first_albums(AlbumOrder::BestNew, 60);
        let playlists = library.playlists();
        let all = async move { Ok((played.await?, new.await?, best.await?, playlists.await?)) };
        read(&self, all, |home, (played, new, best, playlists)| {
            let albums = |albums: Vec<_>| albums.into_iter().map(Thing::Album).collect::<Vec<_>>();
            if [played.len(), new.len(), playlists.len()] == [0; 3] {
                let words = "Add music to your Segno server and it appears here.";
                return home.frame.say("segno-music-symbolic", "No Music Yet", words);
            }
            home.played.replace(albums(played));
            home.show_played();
            home.new.show(&albums(new));
            home.best.show(&albums(best));
            home.playlists.show(&playlists.into_iter().map(Thing::Playlist).collect::<Vec<_>>());
        });
    }
}
