//! The artists played last, then all of them by letter.

use std::{rc::Rc, sync::Arc, time::Duration};

use gtk::{glib, prelude::*};
use segno_client::api::Artist;

use super::{Content, Frame, read_list};
use crate::{
    context::Context,
    thing::Thing,
    widgets::{
        grid::{Grid, Group, Style},
        shelf::Shelf,
        tile::Look,
        tiles::Shape,
    },
};

const SHAPE: Shape = Shape { target: 380, gap: 24, row_gap: 4, rows: 0, columns: 0 };
const ROWS: Style = Style {
    look: Look::Beside { cover: 48, counted: false },
    shape: SHAPE,
    narrow: Shape { target: 300, ..SHAPE },
    above_heading: 0,
    below_heading: 0,
    top: 8,
};

/// How many artists the shelf reads.
const RECENT: usize = 24;
/// So long the list waits for the shelf above it.
const WAIT: Duration = Duration::from_millis(300);
const CIRCLES: Shape = Shape { target: 108, gap: 20, row_gap: 0, rows: 1, columns: 0 };

pub struct Artists {
    context: Rc<Context>,
    frame: Frame,
    recent: Shelf,
    grid: Rc<Grid>,
}

impl Artists {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let grid = Grid::new(context, ROWS);
        let recent = Shelf::new(context, "Recently Played", Look::Round, CIRCLES);
        recent.tiles.set_narrow(Shape { target: 88, gap: 14, ..CIRCLES });
        Rc::new(Self { context: context.clone(), frame: Frame::new(&grid.widget), recent, grid })
    }

    /// Without an answer it stays as it was.
    fn show_recent(&self, artists: Option<Vec<Arc<Artist>>>) {
        let Some(artists) = artists else { return };
        let is_there = !artists.is_empty();
        self.recent.show(&artists.into_iter().map(Thing::Artist).collect::<Vec<_>>());
        self.grid.set_head(is_there.then_some(self.recent.widget.upcast_ref()));
    }
}

impl Content for Artists {
    fn widget(&self) -> gtk::Widget {
        self.frame.stack.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        let library = self.context.library().clone();
        let (recent, weak) = (library.recent_artists(RECENT), Rc::downgrade(&self));
        read_list(
            &self,
            // First, so that the letters do not move down once the shelf comes. The list does without it.
            async move {
                let mut recent = recent;
                let answer = glib::future_with_timeout(WAIT, &mut recent).await;
                let Ok(answer) = answer else {
                    tracing::debug!("the shelf of artists comes later");
                    glib::spawn_future_local(async move {
                        let answer = recent.await;
                        let Some(page) = weak.upgrade() else { return };
                        page.show_recent(answer.ok());
                        page.grid.refill();
                    });
                    return;
                };
                _ = weak.upgrade().map(|page| page.show_recent(answer.ok()));
            },
            (!self.frame.has_content()).then(|| library.artists_start()),
            move || library.artists(),
            |page, artists, _| {
                if artists.is_empty() {
                    let words = "Add music to your Segno server and its artists appear here.";
                    return page.frame.say("segno-artists-symbolic", "No Artists", words);
                }
                let mut groups: Vec<Group> = Vec::new();
                for artist in artists {
                    match groups.last_mut().filter(|(letter, _)| letter.as_ref() == Some(&artist.letter)) {
                        Some((_, things)) => things.push(Thing::Artist(artist)),
                        None => groups.push((Some(artist.letter.clone()), vec![Thing::Artist(artist)])),
                    }
                }
                page.grid.show(groups);
            },
        );
    }
}
