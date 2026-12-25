//! Media keys, the top bar and the lock screen, through MPRIS (REQ-DSK-01). They control the live queue, wherever it
//! plays.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    time::Instant,
};

use gtk::{
    gio::{self, prelude::*},
    glib::{self, Variant, variant::ToVariant},
};
use segno_client::{
    api::{Cover, Repeat},
    machine::lane::Press,
};

use crate::{
    context::Context,
    names,
    pictures::Picture,
    state::{About, State},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// Enough for the lock screen.
const COVER: Picture = Picture::Middle;
/// More than this between where the song is and where it was expected is a jump.
const JUMP_MS: u64 = 1_500;

const INTERFACES: &str = r#"<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/><method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/><property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/><property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/><method name="Previous"/><method name="Pause"/><method name="PlayPause"/>
    <method name="Stop"/><method name="Play"/>
    <method name="Seek"><arg name="Offset" type="x" direction="in"/></method>
    <method name="SetPosition">
      <arg name="TrackId" type="o" direction="in"/><arg name="Position" type="x" direction="in"/>
    </method>
    <method name="OpenUri"><arg name="Uri" type="s" direction="in"/></method>
    <signal name="Seeked"><arg name="Position" type="x"/></signal>
    <property name="PlaybackStatus" type="s" access="read"/><property name="LoopStatus" type="s" access="readwrite"/>
    <property name="Rate" type="d" access="readwrite"/><property name="Shuffle" type="b" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/><property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read"/><property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/><property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/><property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/><property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>"#;

/// What is announced when it changes. The position is not: it is asked for.
const ANNOUNCED: [&str; 10] = [
    "PlaybackStatus",
    "LoopStatus",
    "Shuffle",
    "Metadata",
    "Volume",
    "CanGoNext",
    "CanGoPrevious",
    "CanPlay",
    "CanPause",
    "CanSeek",
];

/// Lives as long as someone is signed in.
pub struct Media {
    context: Weak<Context>,
    bus: RefCell<Option<gio::DBusConnection>>,
    objects: RefCell<Vec<gio::RegistrationId>>,
    name: RefCell<Option<gio::OwnerId>>,
    said: RefCell<HashMap<&'static str, Variant>>,
    /// The cover the file is of.
    cover: RefCell<Option<(Cover, Option<String>)>>,
    /// The song and where it was at a moment, to see jumps.
    was_at: Cell<Option<(u64, Instant)>>,
    was_song: RefCell<String>,
}

impl Media {
    pub fn new(context: &Rc<Context>, application: &gio::Application) -> Rc<Self> {
        let media = Rc::new(Self {
            context: Rc::downgrade(context),
            bus: RefCell::default(),
            objects: RefCell::default(),
            name: RefCell::default(),
            said: RefCell::default(),
            cover: RefCell::default(),
            was_at: Cell::default(),
            was_song: RefCell::default(),
        });
        let Some(bus) = application.dbus_connection() else { return media };
        if let Err(error) = media.register(&bus, application) {
            tracing::warn!(%error, "media keys");
            return media;
        }
        media.bus.replace(Some(bus.clone()));
        let name = format!("org.mpris.MediaPlayer2.{}", names::APP_ID);
        let owner =
            gio::bus_own_name_on_connection(&bus, &name, gio::BusNameOwnerFlags::NONE, |_, _| {}, |_, _| {});
        media.name.replace(Some(owner));
        for about in [About::Live, About::Volume] {
            let changed = Rc::downgrade(&media);
            let Some(window) = context.window.upgrade() else { continue };
            context.state.on(about, &window, move |_, _| _ = changed.upgrade().map(|media| media.changed()));
        }
        media.changed();
        media
    }

    fn register(
        self: &Rc<Self>,
        bus: &gio::DBusConnection,
        application: &gio::Application,
    ) -> Result<(), glib::Error> {
        let node = gio::DBusNodeInfo::for_xml(INTERFACES)?;
        for interface in node.interfaces() {
            let (called, read, written) = (Rc::downgrade(self), Rc::downgrade(self), Rc::downgrade(self));
            let application = application.clone();
            let object = bus
                .register_object(PATH, interface)
                .method_call(move |_, _, _, _, method, arguments, answer| {
                    answer.return_value(None);
                    match method {
                        "Raise" => application.activate(),
                        "Quit" => application.quit(),
                        _ => _ = called.upgrade().map(|media| media.call(method, &arguments)),
                    }
                })
                .property(move |_, _, _, _, property| {
                    let own = own_property(property);
                    own.or_else(|| read.upgrade()?.property(property)).unwrap_or_else(|| false.to_variant())
                })
                .set_property(move |_, _, _, _, property, value| {
                    written.upgrade().is_some_and(|media| media.set(property, &value).is_some())
                })
                .build()?;
            self.objects.borrow_mut().push(object);
        }
        Ok(())
    }

    fn call(&self, method: &str, arguments: &Variant) {
        let Some(context) = self.context.upgrade() else { return };
        let state = &context.state;
        match method {
            "Next" => context.press(Press::Next),
            "Previous" => context.press(Press::Previous),
            "Play" if !state.plays() => context.press(Press::PlayHere),
            // GNOME sends this for the button of a headphone too. After the end of the queue nobody has a pause to go
            // on from, so the music starts where the button is.
            "PlayPause"
                if !state.plays() && state.view().queue.as_ref().is_some_and(|queue| queue.finished) =>
            {
                context.press(Press::PlayHere)
            }
            "PlayPause" => context.play_or_pause(),
            "Pause" | "Stop" if state.plays() => context.play_or_pause(),
            // A start on this computer may be on its way without being shown yet.
            "Pause" | "Stop" => context.press(Press::PauseHere),
            "Seek" => {
                let offset = arguments.child_value(0).get::<i64>().unwrap_or_default() / 1_000;
                self.seek(&context, position(&context).saturating_add_signed(offset));
            }
            "SetPosition" => {
                let song = arguments.child_value(0).str().map(str::to_owned);
                let to = arguments.child_value(1).get::<i64>().unwrap_or(-1) / 1_000;
                // For a song that is over by now it means nothing.
                let length = state.now().as_ref().map_or(0, |now| now.duration_ms);
                if let (true, Ok(to)) = (song == track(state), u64::try_from(to))
                    && (length == 0 || to <= length)
                {
                    self.seek(&context, to);
                }
            }
            _ => {}
        }
    }

    /// Past the end is the next song.
    fn seek(&self, context: &Rc<Context>, to: u64) {
        let length = context.state.now().as_ref().map_or(0, |now| now.duration_ms);
        context.press(if length > 0 && to >= length { Press::Next } else { Press::Seek { position_ms: to } });
    }

    fn property(&self, name: &str) -> Option<Variant> {
        let context = self.context.upgrade()?;
        let state = &context.state;
        let view = state.view();
        let queue = view.queue.as_ref();
        let has_song = state.now().is_some();
        Some(match name {
            "PlaybackStatus" => match () {
                () if !has_song => "Stopped",
                () if state.plays() => "Playing",
                () => "Paused",
            }
            .to_variant(),
            "LoopStatus" => match queue.map(|queue| queue.repeat).unwrap_or_default() {
                Repeat::Off => "None",
                Repeat::All => "Playlist",
                Repeat::One => "Track",
            }
            .to_variant(),
            "Shuffle" => queue.is_some_and(|queue| queue.shuffle).to_variant(),
            "Metadata" => self.metadata(state),
            "Volume" => {
                let (level, muted) = state.volume();
                if muted { 0.0 } else { level }.to_variant()
            }
            "Position" => i64::try_from(position(&context) * 1_000).unwrap_or_default().to_variant(),
            "CanGoNext" => state.can_go_next().to_variant(),
            "CanGoPrevious" | "CanSeek" => state.can_go_back().to_variant(),
            "CanPlay" | "CanPause" => has_song.to_variant(),
            _ => return None,
        })
    }

    fn metadata(&self, state: &State) -> Variant {
        let about = glib::VariantDict::new(None);
        if let (Some(now), Some(track)) = (&*state.now(), track(state)) {
            if let Ok(track) = glib::variant::ObjectPath::try_from(track) {
                about.insert_value("mpris:trackid", &track.to_variant());
            }
            about.insert("mpris:length", i64::try_from(now.duration_ms * 1_000).unwrap_or_default());
            about.insert("xesam:title", &now.title);
            about.insert("xesam:artist", vec![now.artist_name.clone()]);
            about.insert("xesam:album", &now.album_name);
            if let Some((_, Some(file))) = &*self.cover.borrow() {
                about.insert("mpris:artUrl", file);
            }
        }
        about.end()
    }

    fn set(&self, property: &str, value: &Variant) -> Option<()> {
        let context = self.context.upgrade()?;
        match property {
            // A DJ has neither.
            "Shuffle" | "LoopStatus" if context.state.is_dj() => {}
            "Shuffle" => context.press(Press::Shuffle(value.get()?)),
            "LoopStatus" => context.press(Press::Repeat(match value.str()? {
                "Track" => Repeat::One,
                "Playlist" => Repeat::All,
                _ => Repeat::Off,
            })),
            "Volume" if !context.has_volume() => {}
            "Volume" => context.client.volume(value.get::<f64>()?.clamp(0.0, 1.0), false),
            // Only the normal one.
            "Rate" => {}
            _ => return None,
        }
        Some(())
    }

    fn changed(self: &Rc<Self>) {
        let (Some(context), Some(bus)) = (self.context.upgrade(), self.bus.borrow().clone()) else { return };
        self.follow_cover(&context);
        let changes = glib::VariantDict::new(None);
        let mut any = false;
        for name in ANNOUNCED {
            let Some(value) = self.property(name) else { continue };
            if self.said.borrow().get(name) != Some(&value) {
                changes.insert_value(name, &value);
                self.said.borrow_mut().insert(name, value);
                any = true;
            }
        }
        if any {
            let body = Variant::tuple_from_iter([
                PLAYER.to_variant(),
                changes.end(),
                Vec::<String>::new().to_variant(),
            ]);
            let _ = bus.emit_signal(
                None,
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                Some(&body),
            );
        }
        self.tell_jumps(&context, &bus);
    }

    fn tell_jumps(&self, context: &Rc<Context>, bus: &gio::DBusConnection) {
        let (at, now) = (position(context), Instant::now());
        let song = track(&context.state).unwrap_or_default();
        let before = self.was_at.replace(Some((at, now)));
        let same_song = self.was_song.replace(song.clone()) == song;
        let Some((before, then)) = before.filter(|_| same_song) else { return };
        let passed = u64::try_from((now - then).as_millis()).unwrap_or(u64::MAX / 2);
        // Paused in between, it can be anywhere from there to here.
        if at + JUMP_MS < before || at > before + passed + JUMP_MS {
            let body = (i64::try_from(at * 1_000).unwrap_or_default(),).to_variant();
            let _ = bus.emit_signal(None, PATH, PLAYER, "Seeked", Some(&body));
        }
    }

    /// The desktop reads the cover from the cache, so it never sees an address or a token.
    fn follow_cover(self: &Rc<Self>, context: &Rc<Context>) {
        let cover = context.state.now().as_ref().and_then(|now| now.cover.clone());
        if self.cover.borrow().as_ref().map(|(cover, _)| cover) == cover.as_ref() {
            return;
        }
        self.cover.replace(cover.clone().map(|cover| (cover, None)));
        let Some(cover) = cover else { return };
        let (reading, media) =
            (context.library().cover(&cover, context.pictures.size_of(COVER)), Rc::downgrade(self));
        glib::spawn_future_local(async move {
            let Ok(file) = reading.await else { return };
            let Some(media) = media.upgrade() else { return };
            if let Some((shown, address)) = &mut *media.cover.borrow_mut()
                && *shown == cover
            {
                *address = Some(gio::File::for_path(file).uri().into());
            }
            media.changed();
        });
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        _ = self.name.take().map(gio::bus_unown_name);
        if let Some(bus) = self.bus.take() {
            for object in self.objects.take() {
                let _ = bus.unregister_object(object);
            }
        }
    }
}

/// What never changes.
fn own_property(name: &str) -> Option<Variant> {
    Some(match name {
        "CanQuit" | "CanRaise" | "CanControl" => true.to_variant(),
        "HasTrackList" => false.to_variant(),
        "Identity" => names::APP_NAME.to_variant(),
        "DesktopEntry" => names::APP_ID.to_variant(),
        "SupportedUriSchemes" | "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
        "Rate" | "MinimumRate" | "MaximumRate" => 1.0.to_variant(),
        _ => return None,
    })
}

fn position(context: &Rc<Context>) -> u64 {
    context.state.place().map_or(0, |place| place.position(context.client.steady_now()))
}

/// The song at its place in the queue, as D-Bus wants it.
fn track(state: &State) -> Option<String> {
    let now = state.now();
    let now = now.as_ref()?;
    let id: String = now.song_id.bytes().map(|byte| format!("{byte:02x}")).collect();
    let index = now.index.map_or_else(String::new, |index| index.to_string());
    Some(format!("/io/github/segno_app/Segno/song/{index}_{id}"))
}
