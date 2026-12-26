//! Now Playing: the large cover, the song, and the part of the queue that plays, with that song marked (REQ-QUE-08).

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::Arc,
};

use adw::prelude::*;
use gtk::{glib, graphene, gsk, pango, subclass::prelude::*};
use segno_client::{
    api::{Credit, Playlist},
    library::AlbumPage,
};

use super::{
    bar::Room,
    popovers::{DjButton, Output},
    seek::Seek,
    transport::Transport,
    volume::volume_button,
};
use crate::{
    context::{Context, Goto},
    drag, menu,
    pages::album,
    pictures::Picture,
    queue::{self, Of, QueueList},
    state::{About, State},
    thing::Thing,
    widgets::{
        cover::CoverView,
        moving::{Kind, Moving, change_words},
        stars::Stars,
    },
    words,
};

/// From this width on the album stands beside the cover.
const BESIDE: i32 = 900;
const LIST: i32 = 420;
/// Between cover and list.
const GAP: i32 = 64;
/// On the cover and the button of the title bar, which both close it.
const CLOSE: &str = "Close Now Playing (Esc)";
const TOP: i32 = 20;
const BOTTOM: i32 = 40;
const LARGEST: i32 = 600;
/// How wide the buttons and words under a small cover are at least.
const LEAST: i32 = 340;
/// Between artist and album.
const APART: i32 = 10;
/// With less room than this the name of an album says nothing.
const ALBUM: i32 = 60;

mod imp {
    use super::*;

    /// Cover and controls as large as the window allows, which no stock layout can say.
    #[derive(Default)]
    pub struct Stage {
        pub cover: OnceCell<CoverView>,
        pub under: OnceCell<gtk::Widget>,
        pub beside: OnceCell<gtk::Widget>,
        pub is_beside: Cell<bool>,
        /// Told when the list comes or goes.
        pub changed: OnceCell<Box<dyn Fn()>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Stage {
        const NAME: &'static str = "SegnoStage";
        type Type = super::Stage;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Stage {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Stage {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal { (320, 1008, -1, -1) } else { (280, 750, -1, -1) }
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let parts = (self.cover.get(), self.under.get(), self.beside.get());
            let (Some(cover), Some(under), Some(beside)) = parts else { return };
            let is_beside = width >= BESIDE;
            beside.set_child_visible(is_beside);
            let edge = if is_beside { 40 } else { 24 };
            let across = width - 2 * edge - if is_beside { LIST + GAP } else { 0 };
            let least = under.measure(gtk::Orientation::Horizontal, -1).0;
            let under_high = under.measure(gtk::Orientation::Vertical, across.max(least)).0;
            let room = height - TOP - if is_beside { BOTTOM } else { 20 };
            let side = (room - under_high).min(across).clamp(80, LARGEST);
            // The list ends where the buttons do.
            let high = side + under_high;
            if self.is_beside.replace(is_beside) != is_beside {
                // What it changes needs a new layout, which cannot be asked for during one.
                let stage = self.obj().downgrade();
                glib::idle_add_local_once(move || {
                    let stage = stage.upgrade();
                    _ = stage.as_ref().and_then(|stage| stage.imp().changed.get()).map(|changed| changed());
                });
            }
            let column = side.max(least).max(LEAST.min(across));
            let all = if is_beside { column + GAP + LIST } else { column };
            let x = (width - all) / 2;
            let y = TOP + (room - high).max(0) / 2;
            place(cover.upcast_ref(), x + (column - side) / 2, y, side, side);
            place(under, x, y + side, column, under_high);
            if is_beside {
                place(beside, x + column + GAP, y, LIST, high);
            }
        }
    }

    /// Artist and album in one line. A box would cut both when there is no room; here the album gives way first.
    #[derive(Default)]
    pub struct Names;

    #[glib::object_subclass]
    impl ObjectSubclass for Names {
        const NAME: &'static str = "SegnoNames";
        type Type = super::Names;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Names {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Names {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let measure = |child: Option<gtk::Widget>| {
                child.map_or((0, 0), |child| {
                    let (least, natural, ..) = child.measure(orientation, -1);
                    (least, natural)
                })
            };
            let (artist, album) = (measure(self.obj().first_child()), measure(self.obj().last_child()));
            if orientation == gtk::Orientation::Vertical {
                return (artist.0.max(album.0), artist.1.max(album.1), -1, -1);
            }
            let apart = if album.1 > 0 { APART } else { 0 };
            (artist.0, artist.1 + apart + album.1, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let (Some(artist), Some(album)) = (self.obj().first_child(), self.obj().last_child()) else {
                return;
            };
            let natural = |child: &gtk::Widget| child.measure(gtk::Orientation::Horizontal, -1).1;
            let artist_wide = natural(&artist).min(width);
            place(&artist, 0, 0, artist_wide, height);
            let (wanted, room) = (natural(&album), width - artist_wide - APART);
            let has_room = room >= wanted.min(ALBUM);
            album.set_child_visible(has_room);
            if has_room && album.is_visible() {
                place(&album, artist_wide + APART, 0, wanted.min(room), height);
            }
        }
    }

    fn place(child: &gtk::Widget, x: i32, y: i32, width: i32, height: i32) {
        child.measure(gtk::Orientation::Horizontal, -1);
        child.measure(gtk::Orientation::Vertical, width);
        let place = graphene::Point::new(x as f32, y as f32);
        child.allocate(width, height, -1, Some(gsk::Transform::new().translate(&place)));
    }
}

glib::wrapper! {
    pub struct Stage(ObjectSubclass<imp::Stage>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    pub struct Names(ObjectSubclass<imp::Names>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub struct NowPlaying {
    pub widget: adw::ToolbarView,
    context: Rc<Context>,
    pub cover: CoverView,
    title: gtk::Label,
    title_line: Moving,
    /// Artist and album, and what they say.
    names: Moving,
    said: RefCell<(Vec<Credit>, String)>,
    beside: Moving,
    artist: gtk::Box,
    album: gtk::Button,
    album_name: gtk::Label,
    /// Beside the album's name in a small window or with a playlist, else at the head of the list.
    song_stars: Stars,
    /// Between the times: why nothing plays.
    lost: gtk::Label,
    head: gtk::Button,
    head_title: gtk::Label,
    head_words: gtk::Label,
    head_stars: Stars,
    list: Rc<QueueList>,
    /// What the list is.
    of: RefCell<Option<Of>>,
    /// The page of the current song's album, and which was asked for last.
    page: RefCell<Option<Arc<AlbumPage>>>,
    asked: RefCell<Option<String>>,
    stage: Stage,
    output: Rc<Output>,
    dj: DjButton,
    queues: gtk::MenuButton,
    /// Kept, because they follow the music only while someone has them.
    _controls: (Rc<Seek>, Rc<Transport>),
    is_open: Cell<bool>,
}

impl NowPlaying {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let header = adw::HeaderBar::builder().show_title(false).build();
        let close = gtk::Button::builder().icon_name("go-down-symbolic").tooltip_text(CLOSE).build();
        close.set_action_name(Some("app.now-playing"));
        header.pack_start(&close);
        let volume = volume_button(context);
        let output = Output::new(context, &volume);
        let (dj, queues) = (DjButton::new(context), queue::queues_button(context));
        let show_queue =
            gtk::Button::builder().icon_name("sidebar-show-right-symbolic").tooltip_text("Queue").build();
        show_queue.set_action_name(Some("app.queue"));
        // From the end on, where the last three stand on every page.
        header.pack_end(&show_queue);
        header.pack_end(&queues);
        header.pack_end(&dj.widget);
        header.pack_end(&volume);
        header.pack_end(&output.button);

        let cover = CoverView::new(&context.pictures, Picture::NowPlaying).lifted().following();
        let label = |classes: &[&str]| {
            let label = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
            label.set_css_classes(classes);
            label
        };
        let title = label(&["np-title"]);
        let title_line = Moving::new(&title);
        title_line.set_margin_top(16);
        let artist = gtk::Box::default();
        let album_name = label(&["dim-label"]);
        let album = gtk::Button::builder().child(&album_name).css_classes(["flat", "words"]).build();
        album.set_valign(gtk::Align::Center);
        let song_stars = Stars::new(context);
        let credit = gtk::Box::builder().spacing(10).height_request(30).build();
        let names: Names = glib::Object::new();
        artist.set_parent(&names);
        album.set_parent(&names);
        let names = Moving::new(&names);
        credit.append(&names);
        credit.append(&gtk::Box::builder().hexpand(true).build());
        credit.append(&song_stars.widget);
        let seek = Seek::new(context);
        seek.scale.add_css_class("np-scale");
        seek.elapsed.set_xalign(0.0);
        seek.elapsed.set_hexpand(true);
        seek.total.set_xalign(1.0);
        seek.total.set_hexpand(true);
        // The room for the pointer around the bar reaches below them.
        let times = gtk::Box::builder().css_classes(["np-times"]).can_target(false).build();
        times.append(&seek.elapsed);
        let lost = label(&["caption", "dim-label"]);
        times.append(&lost);
        times.append(&seek.total);
        let transport = Transport::new(context, true);
        let under = gtk::Box::new(gtk::Orientation::Vertical, 0);
        for part in [
            title_line.upcast_ref::<gtk::Widget>(),
            credit.upcast_ref(),
            seek.scale.upcast_ref(),
            times.upcast_ref(),
            transport.widget.upcast_ref(),
        ] {
            under.append(part);
        }

        let (head_title, head_words) = (label(&["title-2"]), label(&["dim-label"]));
        let head_stars = Stars::new(context);
        let head_text =
            gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).build();
        let head_link = gtk::Button::builder().child(&head_title).css_classes(["flat", "words"]).build();
        head_link.set_halign(gtk::Align::Start);
        head_text.append(&head_link);
        head_text.append(&head_words);
        let head = gtk::Box::builder().margin_start(12).margin_end(12).margin_bottom(12).spacing(12).build();
        head.append(&head_text);
        head.append(&head_stars.widget);
        let line = gtk::Separator::builder().margin_start(12).margin_end(12).margin_bottom(6).build();

        let list = QueueList::new(context, true);
        let inside = gtk::Box::new(gtk::Orientation::Vertical, 0);
        inside.append(&head);
        inside.append(&line);
        inside.append(&list.stack);
        let beside = Moving::new(&inside);
        let stage: Stage = glib::Object::new();
        for child in [cover.upcast_ref::<gtk::Widget>(), under.upcast_ref(), beside.upcast_ref()] {
            child.set_parent(&stage);
        }
        let _ = stage.imp().cover.set(cover.clone());
        let _ = stage.imp().under.set(under.upcast());
        let _ = stage.imp().beside.set(beside.clone().upcast());
        let widget = adw::ToolbarView::builder().content(&stage).build();
        widget.add_top_bar(&header);
        let now_playing = Rc::new(Self {
            widget,
            context: context.clone(),
            cover,
            title,
            title_line,
            names,
            said: RefCell::default(),
            beside,
            artist,
            album,
            album_name,
            song_stars,
            lost,
            head: head_link,
            head_title,
            head_words,
            head_stars,
            list,
            of: RefCell::default(),
            page: RefCell::default(),
            asked: RefCell::default(),
            stage,
            output,
            dj,
            queues,
            _controls: (seek, transport),
            is_open: Cell::default(),
        });
        let opened = Rc::downgrade(&now_playing);
        now_playing.album.connect_clicked(move |_| {
            let Some(this) = opened.upgrade() else { return };
            let id = this.context.state.now().as_ref().and_then(|now| now.album_id.clone());
            id.inspect(|id| this.context.open(&Goto::Album(id.clone())));
        });
        let opened = Rc::downgrade(&now_playing);
        now_playing.head.connect_clicked(move |_| {
            let Some(this) = opened.upgrade() else { return };
            let page = this.of.borrow().as_ref().and_then(|of| match of {
                Of::Album(id) => Some(Goto::Album(id.clone())),
                Of::Playlist(id) => Some(Goto::Playlist(id.clone())),
                Of::Singles => None,
            });
            page.inspect(|page| this.context.open(page));
        });
        let shown = Rc::downgrade(&now_playing);
        menu::attach(&now_playing.cover, context, move |_, _| Some((shown.upgrade()?.thing()?, None)));
        let shown = Rc::downgrade(&now_playing);
        drag::source(&now_playing.cover, context, move || drag::Load::of(vec![shown.upgrade()?.thing()?]));
        // As the cover in the player bar opens it.
        now_playing.cover.set_tooltip_text(Some(CLOSE));
        let click = gtk::GestureClick::new();
        let closed = Rc::downgrade(context);
        click.connect_released(move |_, _, _, _| {
            let window = closed.upgrade().and_then(|context| context.window.upgrade());
            window.and_then(|window| window.shell()).inspect(|shell| shell.close_now_playing());
        });
        now_playing.cover.add_controller(click);
        let turned = Rc::downgrade(&now_playing);
        let changed = move || _ = turned.upgrade().map(|this| this.follow());
        _ = now_playing.stage.imp().changed.set(Box::new(changed));
        let live = Rc::downgrade(&now_playing);
        let show = move |_: &adw::ToolbarView, _: &State| _ = live.upgrade().map(|this| this.follow());
        context.state.on(About::Live, &now_playing.widget, show);
        now_playing
    }

    pub fn set_room(&self, room: Room) {
        // At least as wide as Play On and the volume.
        self.output.set_place(74, 0, room > Room::Small);
        self.dj.set_named(room > Room::Tight);
        self.queues.set_visible(room > Room::Small);
    }

    pub fn set_open(self: &Rc<Self>, open: bool) {
        self.is_open.set(open);
        self.follow();
    }

    /// The playlist that plays, else the album of the song.
    fn thing(&self) -> Option<Thing> {
        if let Some(Of::Playlist(id)) = &*self.of.borrow()
            && !self.context.is_deleted(id)
        {
            let (view, songs) = (self.context.state.view(), self.context.state.songs());
            let queue = view.queue.as_ref()?;
            let length = queue.items.iter().filter_map(|id| songs.get(id)).map(|song| song.duration_ms);
            return Some(Thing::Playlist(Arc::new(Playlist {
                id: id.clone(),
                name: queue.name.clone(),
                comment: None,
                song_count: queue.items.len(),
                duration_ms: length.sum(),
                cover: self.context.state.now().as_ref().and_then(|now| now.cover.clone()),
                accent: None,
                window_colors: None,
                owner: None,
                // Its version isn't known here.
                read_only: true,
                version: 0,
                updated_at: None,
                mosaic: None,
            })));
        }
        let album_id = self.context.state.now().as_ref()?.album_id.clone()?;
        self.page_of(&album_id).map(|page| Thing::Album(page.album.clone()))
    }

    fn page_of(&self, album_id: &str) -> Option<Arc<AlbumPage>> {
        self.page.borrow().clone().filter(|page| page.album.id == album_id)
    }

    /// Something in the library changed.
    pub fn read_again(self: &Rc<Self>) {
        self.asked.take();
        self.follow();
    }

    fn follow(self: &Rc<Self>) {
        if !self.is_open.get() {
            return;
        }
        let state = &self.context.state;
        if state.now().is_none() {
            return;
        }
        self.show_part();
        let album_id = {
            let now = state.now();
            let Some(now) = &*now else { return };
            self.cover.show(now.cover.as_ref(), "segno-music-symbolic");
            change_words(&self.title_line, &self.title, &now.title);
            self.lost.set_label(&state.lost().unwrap_or_default());
            let rated = now.album_id.as_deref().map(|id| (id, now.album_rating));
            let is_album = matches!(&*self.of.borrow(), Some(Of::Album(_)));
            // The list says it already when it is the album's.
            let is_said = self.stage.imp().is_beside.get() && is_album;
            self.song_stars.show(state, rated.filter(|_| !is_said));
            self.head_stars.show(state, rated.filter(|_| is_album));
            let mut credit =
                state.songs().get(&now.song_id).map(|song| song.credit.clone()).unwrap_or_default();
            if credit.is_empty() {
                credit.push(Credit { text: now.artist_name.clone(), artist_id: None });
            }
            let album = if is_said { String::new() } else { now.album_name.clone() };
            self.show_names(credit, album);
            // A playlist's page says it all.
            let is_playlist = matches!(&*self.of.borrow(), Some(Of::Playlist(_)));
            now.album_id.clone().filter(|_| !is_playlist)
        };
        self.album.set_sensitive(true);
        if *self.asked.borrow() == album_id {
            return;
        }
        self.asked.replace(album_id.clone());
        let Some(id) = album_id else { return };
        let (library, weak) = (self.context.library().clone(), Rc::downgrade(self));
        glib::spawn_future_local(async move {
            let read = library.album(&id).await.ok();
            // Only if nothing else was asked for meanwhile.
            if let Some(this) = weak.upgrade().filter(|this| this.asked.borrow().as_ref() == Some(&id)) {
                match read {
                    Some(read) => {
                        this.page.replace(Some(read));
                        this.show_part();
                    }
                    // The next change asks again.
                    None => _ = this.asked.take(),
                }
            }
        });
    }

    fn show_names(&self, credit: Vec<Credit>, album: String) {
        if *self.said.borrow() == (credit.clone(), album.clone()) {
            return;
        }
        let (before, album_before) = self.said.replace((credit.clone(), album.clone()));
        let text = |credit: &[Credit]| credit.iter().map(|part| part.text.as_str()).collect::<String>();
        let change = || {
            album::credit_line(&self.context, &self.artist, &credit, "");
            self.album.set_visible(!album.is_empty());
            self.album_name.set_label(&album);
        };
        // The same words with a link now, or without the album because the list says it: nothing to lead over.
        if text(&before) == text(&credit) && (album.is_empty() || album_before.is_empty()) {
            change();
        } else {
            self.names.change(Kind::Words, None, || true, change);
        }
    }

    fn show_part(&self) {
        let state = &self.context.state;
        let (view, songs, missing) = (state.view(), state.songs(), state.missing());
        let Some((queue, now)) = view.queue.as_ref().zip(state.stands_at()) else {
            return;
        };
        let (of, places) = queue::part(queue, now);
        let ids = &queue.items[places];
        // Until all of its songs are read, the one before stays.
        if !ids.iter().all(|id| songs.contains_key(id) || missing.contains(id)) {
            return;
        }
        let show = || {
            self.list.follow();
            self.show_head(&of, &queue.name, ids);
        };
        match self.of.replace(Some(of.clone())) {
            Some(before) if before != of => self.beside.change(Kind::List, None, || true, show),
            _ => show(),
        }
    }

    fn show_head(&self, of: &Of, name: &str, ids: &[String]) {
        let songs = self.context.state.songs();
        let songs: Vec<_> = ids.iter().filter_map(|id| songs.get(id)).collect();
        let name = match of {
            Of::Album(_) => songs.first().map_or("", |song| &song.album_name),
            Of::Playlist(_) => name,
            Of::Singles => "Up Next",
        };
        self.head_title.set_label(name);
        let leads = match of {
            Of::Album(_) => true,
            Of::Playlist(id) => !self.context.is_deleted(id),
            Of::Singles => false,
        };
        self.head.set_can_target(leads);
        self.head.set_focusable(leads);
        let page = if let Of::Album(id) = of { self.page_of(id) } else { None };
        let year = page.and_then(|page| page.album.first_year()).map(|year| year.to_string());
        let length = songs.iter().map(|song| song.duration_ms).sum();
        let about = [year, Some(words::songs(ids.len())), Some(words::length(length))];
        self.head_words.set_label(&about.into_iter().flatten().collect::<Vec<_>>().join(" · "));
    }
}
