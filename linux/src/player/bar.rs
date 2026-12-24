//! The player bar on every page (REQ-QUE-06). Nothing in it moves between songs.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{glib, pango, prelude::*};

use super::{
    popovers::Output,
    seek::Seek,
    transport::Transport,
    volume::{volume, volume_button},
};
use crate::{
    context::Context,
    drag,
    pictures::Picture,
    state::{About, State},
    widgets::{
        cover::CoverView,
        moving::{Moving, change_words},
    },
};

/// The transport and the seek row, whose bar is 480 then. A longer one is no better to aim at.
const WIDEST_MIDDLE: i32 = 778;
/// The song in a wide window, and so the right part too, that the middle stands in the middle.
const WIDE_SIDE: i32 = 480;
/// Play On and the volume.
const RIGHT: i32 = 174;

/// How much of it a window has room for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Room {
    /// The song, Previous, Play and Next, with the place in the song as a line.
    Small,
    /// Everything, but icons for device and volume.
    Tight,
    Medium,
    #[default]
    Full,
    /// The seek bar has its greatest length, and the song gets more room.
    Wide,
}

pub struct Bar {
    pub widget: gtk::Box,
    context: Rc<Context>,
    song: gtk::Button,
    pub cover: CoverView,
    title: gtk::Label,
    subtitle: gtk::Label,
    /// Around the two, for when they change.
    lines: [Moving; 2],
    /// The song, and the large covers that are read ahead for it.
    expected: RefCell<(String, Vec<glib::JoinHandle<()>>)>,
    transport: Rc<Transport>,
    seek: Rc<Seek>,
    seek_row: gtk::Box,
    right: gtk::Box,
    output: Rc<Output>,
    volume: gtk::Box,
    volume_button: gtk::MenuButton,
    progress: gtk::ProgressBar,
    room: Cell<Room>,
}

impl Bar {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let cover = CoverView::sized(&context.pictures, 44).following();
        let label = |class| {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes([class])
                .build();
            // Its own length must not reach the bar.
            label.set_max_width_chars(1);
            label.set_hexpand(true);
            label
        };
        let (title, subtitle) = (label("heading"), label("caption"));
        subtitle.add_css_class("dim-label");
        let words =
            gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(1).hexpand(true).build();
        words.set_valign(gtk::Align::Center);
        let lines = [Moving::new(&title), Moving::new(&subtitle)];
        lines.iter().for_each(|line| words.append(line));
        let inside = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        // It opens upwards.
        let opens = gtk::Image::from_icon_name("go-up-symbolic");
        opens.add_css_class("opens");
        let over = gtk::Overlay::builder().child(&cover).valign(gtk::Align::Center).build();
        over.add_overlay(&opens);
        inside.append(&over);
        inside.append(&words);
        let song = gtk::Button::builder().child(&inside).tooltip_text("Show Now Playing").build();
        song.set_css_classes(&["flat", "song-button"]);
        song.set_action_name(Some("app.now-playing"));

        let transport = Transport::new(context, false);
        let seek = Seek::new(context);
        let seek_row = gtk::Box::builder().spacing(10).hexpand(true).build();
        seek.scale.set_hexpand(true);
        seek_row.append(&seek.elapsed);
        seek_row.append(&seek.scale);
        seek_row.append(&seek.total);
        let right = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let (volume, volume_button) = (volume(context, 92), volume_button(context));
        volume_button.add_css_class("flat");
        let volumes = gtk::Box::default();
        volumes.append(&volume_button);
        volumes.append(&volume);
        let output = Output::new(context, &volumes);
        for button in [&output.button, &volume_button] {
            // Below the bar the window ends.
            button.set_direction(gtk::ArrowType::Up);
        }
        right.append(&output.button);
        right.append(&volumes);

        let middle = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        middle.append(&transport.widget);
        middle.append(&seek_row);
        let clamp = adw::Clamp::builder().unit(adw::LengthUnit::Px).child(&middle);
        let clamp = clamp.maximum_size(WIDEST_MIDDLE).tightening_threshold(WIDEST_MIDDLE).build();
        let row = gtk::Box::builder().spacing(18).css_classes(["playerbar"]).build();
        row.append(&song);
        row.append(&clamp);
        row.append(&right);
        let progress = gtk::ProgressBar::builder().css_classes(["thin"]).visible(false).build();
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&progress);
        widget.append(&row);

        let context = context.clone();
        let bar = Rc::new(Self {
            widget,
            context,
            song,
            cover,
            title,
            subtitle,
            lines,
            expected: RefCell::default(),
            transport,
            seek,
            seek_row,
            right,
            output,
            volume,
            volume_button,
            progress,
            room: Cell::default(),
        });
        let shown = Rc::downgrade(&bar);
        bar.context
            .state
            .on(About::Live, &bar.widget, move |_, state| _ = shown.upgrade().map(|bar| bar.show(state)));
        let ticks = Rc::downgrade(&bar);
        // In a small window there is only the line, and the seek bar is not on the screen to move it.
        bar.seek.scale.adjustment().connect_value_changed(move |_| _ = ticks.upgrade().map(|bar| bar.tick()));
        let ticks = Rc::downgrade(&bar);
        glib::timeout_add_seconds_local(1, move || match ticks.upgrade() {
            Some(bar) => {
                if bar.room.get() == Room::Small && bar.widget.is_mapped() {
                    bar.seek.follow();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        let dragged = Rc::downgrade(&bar);
        drag::source(&bar.song, &bar.context, move || {
            let bar = dragged.upgrade()?;
            let id = bar.context.state.now().as_ref()?.song_id.clone();
            let song = bar.context.state.songs().get(&id)?.clone();
            drag::Load::of(vec![crate::thing::Thing::Song(song)])
        });
        bar.set_room(Room::Full);
        bar.show(&bar.context.state);
        bar
    }

    fn tick(&self) {
        self.progress.set_fraction(self.seek.part().clamp(0.0, 1.0));
    }

    pub fn set_room(&self, room: Room) {
        self.room.set(room);
        let (narrow, full) = (room == Room::Small, room >= Room::Full);
        // As wide as Play On and the volume together, so that nothing else moves.
        let (width, end) = if full { (168, 6) } else { (72, 0) };
        self.output.set_place(width, end, full);
        self.volume.set_visible(full);
        self.volume_button.set_visible(!full);
        for part in [self.seek_row.upcast_ref::<gtk::Widget>(), self.right.upcast_ref()] {
            part.set_visible(!narrow);
        }
        for button in [&self.transport.shuffle, &self.transport.repeat] {
            button.set_visible(!narrow);
        }
        self.progress.set_visible(narrow);
        self.song.set_hexpand(narrow);
        self.song.set_width_request(match room {
            Room::Small => -1,
            Room::Tight => 186,
            Room::Medium => 230,
            Room::Full => 270,
            Room::Wide => WIDE_SIDE,
        });
        self.right.set_margin_start(if room == Room::Wide { WIDE_SIDE - RIGHT } else { 0 });
        self.seek.follow();
    }

    /// The covers Now Playing will want, of this song and of the next album.
    fn expect_covers(&self, state: &State, song: &str) {
        if self.expected.borrow().0 == song {
            return;
        }
        let songs = state.songs();
        let view = state.view();
        let index = state.now().as_ref().map_or(0, |now| now.index);
        let now = state.now().as_ref().and_then(|now| now.cover.clone());
        let queued = view.queue.iter().flat_map(|queue| queue.items.iter().skip(index + 1));
        let mut covers = queued.filter_map(|id| songs.get(id)?.cover.clone());
        let next = covers.find(|cover| now.as_ref().is_none_or(|now| now.id != cover.id));
        let reads = now
            .iter()
            .chain(&next)
            .map(|cover| self.context.pictures.expect(cover, Picture::NowPlaying))
            .collect();
        let (_, before) = self.expected.replace((song.to_owned(), reads));
        before.iter().for_each(glib::JoinHandle::abort);
    }

    /// Without a song there is no bar.
    fn show(&self, state: &State) {
        let now = state.now();
        self.widget.set_visible(now.is_some());
        let Some(now) = &*now else { return };
        self.cover.show(now.cover.as_ref(), "segno-music-symbolic");
        change_words(&self.lines[0], &self.title, &now.title);
        self.expect_covers(state, &now.song_id);
        let words = match (now.artist_name.as_str(), now.album_name.as_str()) {
            (artist, "") => artist.to_owned(),
            ("", album) => album.to_owned(),
            (artist, album) => format!("{artist} · {album}"),
        };
        let lost = state.lost();
        change_words(&self.lines[1], &self.subtitle, lost.as_ref().unwrap_or(&words));
        // The line may be too long for the bar.
        self.song.set_tooltip_text(Some(lost.as_deref().unwrap_or("Show Now Playing")));
        let lost = lost.map(|lost| format!(" {lost}.")).unwrap_or_default();
        let name = format!("{}, {words}.{lost} Show Now Playing", now.title);
        self.song.update_property(&[gtk::accessible::Property::Label(&name)]);
    }
}
