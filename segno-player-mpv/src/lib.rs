//! Sound through libmpv, for `segno-client`. All knowledge of libmpv's playlist and event order stays in this crate.
#![allow(unsafe_code)]

mod stream;
mod sys;

use std::{
    ffi::{CString, c_char, c_int, c_void},
    path::PathBuf,
    ptr,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use segno_client::player::{Command, Event, FADE, Item, Media, Player, Reason, StartId};
use stream::Songs;

/// How often the place is told while a song plays.
const PLACE_EVERY: Duration = Duration::from_secs(1);
/// So much of a song that was heard stays in memory, in bytes.
const MOST_BEHIND: u32 = 32 << 20;
/// Freed memory goes back to the system when a song has sounded for so long without a seek. The next one is read ahead by
/// then, and no join is near.
const TRIM_AFTER: Duration = Duration::from_secs(8);

/// How long the sound output may still play the song before when nothing of the next one has come. Then the next one is
/// told all the same, so that it can be seen loading.
const LONGEST_TAIL: Duration = Duration::from_millis(500);

/// PipeWire wakes up too late for the first 21 ms of a stream (REQ-SND-02). On Linux that hits a silence that is played
/// there.
const NEEDS_SILENCE: bool = cfg!(target_os = "linux");

/// In seconds. More than the 43 ms that PipeWire takes at once at most by default.
const SILENCE: f64 = 0.05;

/// libmpv's filter with the silence before a song, by a name to take it away again.
const SILENCE_BEFORE: &str = "@before";

/// The filter that lets a song come up from silence. Before its beginning it would be silent, so a seek takes it away.
const FADE_IN: &str = "@up";

/// PipeWire leaves out the first 21 ms of a stream (REQ-SND-02). There a fade-in begins after them, or it would begin with
/// a jump. In seconds.
const FADE_IN_AFTER: f64 = 0.022;

/// How often a fade-out goes a step down.
const FADE_STEP: Duration = Duration::from_millis(10);

/// The sound output takes about 21 ms at once, so the last step of a fade-out is heard that much later.
const FADE_HEARD: Duration = Duration::from_millis(25);

/// libmpv ends a song within milliseconds. Should it not, the player goes on all the same.
const LONGEST_STOP: Duration = Duration::from_millis(500);
/// A song stays open for so long after a Pause (REQ-SND-10).
const KEPT: Duration = Duration::from_secs(600);
/// In a song that is open. What is not there by then has to be read again.
const LONGEST_WAY: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The desktop's default output. It follows when that changes.
    Desktop,
    /// Plays in real time without sound, for tests.
    Silent,
    /// Writes 32-bit float stereo at this rate as fast as it can, for tests.
    /// `silence`: with the silence at the start that Linux needs.
    /// `keeps`: goes on in the same file when the output opens again. Otherwise the file begins anew then, and a test sees
    /// the gap that would be heard.
    File { path: PathBuf, rate: u32, silence: bool, keeps: bool },
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("libmpv could not be started")]
    Create,
    #[error("libmpv does not know the option {0}")]
    Option(String),
    #[error(transparent)]
    Thread(#[from] std::io::Error),
}

pub struct MpvPlayer {
    mpv: Arc<Mpv>,
    inputs: mpsc::Sender<Input>,
    thread: Option<JoinHandle<()>>,
}

enum Input {
    Command(Command),
    Quit,
}

impl MpvPlayer {
    /// `app` is the name the desktop shows beside the volume. `tell` gets the events, on a thread of the player.
    ///
    /// To be called at the start of the app: libmpv needs the decimal point, which is a setting of the whole process.
    pub fn start(
        app: &str,
        output: &Output,
        tell: impl Fn(Event) + Send + 'static,
    ) -> Result<Self, StartError> {
        // SAFETY: a constant text. The app's toolkit has set the user's locale by now and does not change it again.
        unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
        let mpv = Arc::new(Mpv::new(app, output)?);
        let (inputs, receiver) = mpsc::channel();
        let engine = Engine {
            mpv: mpv.clone(),
            inputs: receiver,
            tell: Box::new(tell),
            current: None,
            ahead: None,
            next: None,
            is_next_told: true,
            withdrawn: Vec::new(),
            fade: None,
            kept: None,
            longest_way: LONGEST_WAY,
            silence: match output {
                Output::Desktop => NEEDS_SILENCE,
                Output::Silent => false,
                Output::File { silence, .. } => *silence,
            },
            freed: 0,
        };
        let thread = thread::Builder::new().name("segno-player".into()).spawn(move || engine.run())?;
        Ok(Self { mpv, inputs, thread: Some(thread) })
    }

    fn input(&self, input: Input) {
        let _ = self.inputs.send(input);
        self.mpv.wake();
    }
}

impl Player for MpvPlayer {
    fn send(&self, command: Command) {
        self.input(Input::Command(command));
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.input(Input::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// libmpv itself. Its functions may be called from any thread.
struct Mpv {
    handle: sys::Handle,
    songs: Box<Songs>,
}

// SAFETY: client.h: "The client API is generally fully thread-safe". Only `wait` must stay on one thread.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

/// Such as "0.41.0".
#[must_use]
pub fn libmpv_version() -> Option<String> {
    // SAFETY: takes nothing; the handle is checked and destroyed.
    let handle = unsafe { sys::mpv_create() };
    if handle.is_null() {
        return None;
    }
    let mpv = Mpv { handle, songs: Box::default() };
    // SAFETY: a valid handle that is not running yet.
    (unsafe { sys::mpv_initialize(handle) } >= 0).then_some(())?;
    let version = mpv.words("mpv-version")?;
    // "mpv v0.41.0", and with a dash what a distribution adds.
    let version = version.trim_start_matches("mpv ").trim_start_matches('v');
    Some(version.split(['-', ' ']).next()?.to_owned())
}

impl Mpv {
    fn new(app: &str, output: &Output) -> Result<Self, StartError> {
        // SAFETY: no preconditions besides the locale, see `MpvPlayer::start`.
        let handle = unsafe { sys::mpv_create() };
        if handle.is_null() {
            return Err(StartError::Create);
        }
        let mpv = Self { handle, songs: Box::default() };
        let mut options = vec![
            ("config", "no".to_owned()),
            ("vid", "no".into()),
            ("idle", "yes".into()),
            ("ytdl", "no".into()),
            ("load-scripts", "no".into()),
            ("input-default-bindings", "no".into()),
            ("terminal", "no".into()),
            // A song never makes libmpv open anything else.
            ("access-references", "no".into()),
            ("audio-client-name", app.into()),
            ("force-media-title", app.into()),
            ("gapless-audio", "weak".into()),
            ("prefetch-playlist", "yes".into()),
            // For the fade-out: a song that is kept at its end does not pause.
            ("keep-open-pause", "no".into()),
            // Whole songs ahead, and with them the next one, so that a short outage is not heard (REQ-SND-04). mpv does
            // this by itself only for its own network streams.
            ("cache", "yes".into()),
            // On a line that is too slow for the song, a few seconds of music and then a wait, not many short pieces.
            ("cache-pause", "yes".into()),
            ("cache-pause-wait", "3".into()),
            ("demuxer-max-bytes", "256MiB".into()),
            ("demuxer-max-back-bytes", MOST_BEHIND.to_string()),
            ("hr-seek", "yes".into()),
            // The core works out the gain (REQ-SND-03).
            ("replaygain", "no".into()),
            // One format for all songs, so that the output stays open between 16 and 24 bit.
            ("audio-format", "float".into()),
            ("demuxer-lavf-probe-info", "yes".into()),
        ];
        match output {
            Output::Desktop => {}
            Output::Silent => options.push(("ao", "null".into())),
            Output::File { path, rate, keeps, .. } => options.extend([
                ("ao", "pcm".into()),
                ("ao-pcm-waveheader", "no".into()),
                ("ao-pcm-append", if *keeps { "yes" } else { "no" }.into()),
                ("ao-pcm-file", path.to_string_lossy().into_owned()),
                ("audio-samplerate", rate.to_string()),
                ("audio-channels", "stereo".into()),
            ]),
        }
        for (name, value) in options {
            let (key, value) = (text(name), text(&value));
            // SAFETY: two valid texts.
            let code = unsafe { sys::mpv_set_option_string(handle, key.as_ptr(), value.as_ptr()) };
            // A libmpv without scripts, as in Segno for Windows, has none to turn off.
            let is_absent = ["ytdl", "load-scripts"].contains(&name) && code == sys::ERROR_OPTION_NOT_FOUND;
            if code < 0 && !is_absent {
                return Err(StartError::Option(name.into()));
            }
        }
        let songs = ptr::from_ref::<Songs>(&mpv.songs).cast_mut().cast();
        // SAFETY: `songs` is boxed and lives until after `mpv_terminate_destroy`.
        let ready = unsafe {
            sys::mpv_initialize(handle) >= 0
                && sys::mpv_stream_cb_add_ro(handle, stream::PROTOCOL.as_ptr(), songs, stream::open) >= 0
        };
        if ready { Ok(mpv) } else { Err(StartError::Create) }
    }

    fn command(&self, arguments: &[&str]) -> bool {
        let arguments: Vec<CString> = arguments.iter().map(|argument| text(argument)).collect();
        let mut pointers: Vec<*const c_char> = arguments.iter().map(|argument| argument.as_ptr()).collect();
        pointers.push(ptr::null());
        // SAFETY: valid texts, ended by a null pointer.
        unsafe { sys::mpv_command(self.handle, pointers.as_ptr()) >= 0 }
    }

    /// libmpv keeps the data of songs that are over, until its next packets take their places. It drops all of it when an
    /// option for the size of its cache gets smaller, so each time that option gets a byte smaller. `times` is how often.
    ///
    /// This is a side effect in libmpv 0.41.0 (`thread_work` in demux/demux.c), not a promise. The test
    /// `songs_that_are_over_leave_the_memory` notices when it is gone. Nothing but memory is lost then.
    fn free_old_songs(&self, times: u32) {
        self.command(&["set", "demuxer-max-back-bytes", &MOST_BEHIND.saturating_sub(times).to_string()]);
    }

    fn seek(&self, ms: u64) {
        #[allow(clippy::cast_precision_loss)]
        let seconds = (ms as f64 / 1000.0).to_string();
        self.command(&["seek", &seconds, "absolute+exact"]);
    }

    /// From 0 to 1, beside the user's volume. Heard at once, also in what the sound output has not played yet.
    fn fade_to(&self, level: f64) {
        // The lowest that libmpv takes by default. Nobody hears it.
        let gain = (20.0 * level.log10()).max(-96.0);
        self.command(&["set", "volume-gain", &gain.to_string()]);
    }

    fn words(&self, name: &str) -> Option<String> {
        let mut value: *mut std::ffi::c_char = std::ptr::null_mut();
        if !self.property(name, sys::FORMAT_STRING, (&raw mut value).cast()) || value.is_null() {
            return None;
        }
        // SAFETY: libmpv gave a text that ends with a null, and it is copied before it is freed.
        let words = unsafe { std::ffi::CStr::from_ptr(value) }.to_string_lossy().into_owned();
        // SAFETY: from `mpv_get_property`, and used no more.
        unsafe { sys::mpv_free(value.cast()) };
        Some(words)
    }

    fn number(&self, name: &str) -> Option<i64> {
        let mut value = 0_i64;
        self.property(name, sys::FORMAT_INT64, (&raw mut value).cast()).then_some(value)
    }

    /// The song came too slowly, and libmpv waits until some of it is there again.
    fn is_waiting(&self) -> bool {
        self.flag("paused-for-cache")
    }

    /// Not at the new place yet. Until then libmpv tells the old one.
    fn is_seeking(&self) -> bool {
        self.flag("seeking")
    }

    fn flag(&self, name: &str) -> bool {
        let mut value: c_int = 0;
        self.property(name, sys::FORMAT_FLAG, (&raw mut value).cast()) && value != 0
    }

    /// In seconds. Below 0 while the sound output still plays the song before, or its own silence before the first sample:
    /// `time-pos` would say 0 there. That one also knows the place while nothing sounds.
    fn place(&self) -> Option<f64> {
        self.audio_place().or_else(|| self.seconds("time-pos"))
    }

    fn audio_place(&self) -> Option<f64> {
        self.seconds("audio-pts")
    }

    fn seconds(&self, name: &str) -> Option<f64> {
        let mut value = 0_f64;
        self.property(name, sys::FORMAT_DOUBLE, (&raw mut value).cast()).then_some(value)
    }

    fn property(&self, name: &str, format: c_int, value: *mut c_void) -> bool {
        let name = text(name);
        // SAFETY: `value` points to a variable of the type that `format` names.
        unsafe { sys::mpv_get_property(self.handle, name.as_ptr(), format, value) >= 0 }
    }

    fn wake(&self) {
        // SAFETY: the handle lives as long as `self`.
        unsafe { sys::mpv_wakeup(self.handle) }
    }

    /// The next event. Only for the player's own thread.
    fn wait(&self, longest: Duration) -> Happened {
        // SAFETY: the event and its data are valid until the next call, and are copied here.
        unsafe {
            let event = &*sys::mpv_wait_event(self.handle, longest.as_secs_f64());
            match event.id {
                sys::EVENT_START_FILE => Happened::Started((*event.data.cast::<sys::StartFile>()).entry),
                sys::EVENT_END_FILE => {
                    let end = &*event.data.cast::<sys::EndFile>();
                    Happened::Over { entry: end.entry, reason: end.reason, error: end.error }
                }
                sys::EVENT_PLAYBACK_RESTART => Happened::Sounding,
                sys::EVENT_SHUTDOWN => Happened::Shutdown,
                0 => Happened::Nothing,
                _ => Happened::Other,
            }
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: the last use of the handle. It cancels and closes all streams, `songs` still lives.
        unsafe { sys::mpv_terminate_destroy(self.handle) }
    }
}

enum Happened {
    Started(i64),
    Over {
        entry: i64,
        reason: c_int,
        error: c_int,
    },
    Sounding,
    Shutdown,
    Other,
    /// No event waits.
    Nothing,
}

/// A song in libmpv's playlist, by libmpv's id for it.
#[derive(Clone)]
struct Entry {
    id: i64,
    item: Item,
    /// The start in its address. An older one when libmpv had read the song ahead for that.
    address: StartId,
}

/// What a song is loaded with besides its gain.
#[derive(Default)]
struct Extra {
    /// Silence before it.
    before: bool,
    fades_in: bool,
}

struct Current {
    entry: Entry,
    /// libmpv has turned to it. Before that its events are about the song before.
    started: bool,
    sounding: bool,
    /// The place told last.
    ms: u64,
    /// When the place is told again.
    due: Instant,
    /// When freed memory goes back to the system. Once in each song.
    trim: Option<Instant>,
    /// A seek that came before there was anything to seek in.
    seek: Option<u64>,
}

/// libmpv turns to the next song when it has read the one before to its end. The sound output still has about a quarter
/// of a second of that then, and until it is played all commands are about the song that is heard.
struct Ahead {
    entry: Entry,
    /// Another next song was named just before libmpv turned to this one.
    is_withdrawn: bool,
    since: Instant,
    /// Its first samples are at the sound output.
    ready: bool,
}

/// What goes down to silence after a Pause. Nobody is told of it any more.
struct Fade {
    /// What libmpv plays.
    entry: Entry,
    /// What followed.
    next: Option<Entry>,
    since: Instant,
    /// When it was at silence.
    silent: Option<Instant>,
}

/// A song after a Pause. libmpv has it open still, paused and at silence, so that Resume need not load it again.
struct Kept {
    entry: Entry,
    /// What followed. libmpv may have read it ahead.
    next: Option<Entry>,
    until: Instant,
}

/// How loud it is after so long.
fn level_after(gone: Duration) -> f64 {
    1.0 - (gone.as_secs_f64() / FADE.as_secs_f64()).min(1.0)
}

struct Engine {
    mpv: Arc<Mpv>,
    inputs: mpsc::Receiver<Input>,
    tell: Box<dyn Fn(Event) + Send>,
    /// The song that is heard.
    current: Option<Current>,
    ahead: Option<Ahead>,
    /// What libmpv plays after `ahead`, or after `current`.
    next: Option<Entry>,
    /// `NextIs` for `next` has to wait until `ahead` is told, which is the song before it.
    is_next_told: bool,
    /// Replaced as the next song. libmpv may have gone on to one of them all the same.
    withdrawn: Vec<Entry>,
    fade: Option<Fade>,
    kept: Option<Kept>,
    /// `LONGEST_WAY`, except in tests.
    longest_way: Duration,
    /// See `NEEDS_SILENCE`.
    silence: bool,
    /// How often `free_old_songs` ran.
    freed: u32,
}

impl Engine {
    fn run(mut self) {
        while self.turn() {}
    }

    /// `false` when the player is over.
    fn turn(&mut self) -> bool {
        // First what happened, then the commands: they are meant for the state after it.
        let mut wait = self.wait();
        loop {
            match self.mpv.wait(wait) {
                Happened::Nothing => break,
                Happened::Shutdown => return false,
                happened => self.happened(&happened),
            }
            wait = Duration::ZERO;
        }
        // Before the commands: its end takes events away, and the one that wakes the player for a command may be among them.
        self.fade_on();
        if self.kept.as_ref().is_some_and(|kept| kept.until <= Instant::now()) {
            self.let_go();
        }
        while let Ok(input) = self.inputs.try_recv() {
            match input {
                Input::Command(command) => self.command(command),
                Input::Quit => return false,
            }
        }
        if self.wait_for_ahead().is_some_and(|wait| wait.is_zero()) {
            self.turn_to_ahead();
        }
        self.tell_place(false);
        true
    }

    /// Until there is something to do without an event or a command.
    fn wait(&self) -> Duration {
        if self.fade.is_some() {
            return FADE_STEP;
        }
        let place = self.current.as_ref().filter(|current| current.sounding && self.ahead.is_none());
        let place = place.map(|current| current.due.saturating_duration_since(Instant::now()));
        let kept = self.kept.as_ref().map(|kept| kept.until.saturating_duration_since(Instant::now()));
        self.wait_for_ahead().or(place).or(kept).unwrap_or(Duration::from_secs(60))
    }

    /// Until the song before is heard to its end.
    fn wait_for_ahead(&self) -> Option<Duration> {
        let ahead = self.ahead.as_ref()?;
        Some(if ahead.ready {
            // Without a place it is over already: a song shorter than what the sound output takes at once.
            Duration::from_secs_f64((-self.mpv.audio_place().unwrap_or(0.0)).max(0.0))
        } else {
            LONGEST_TAIL.saturating_sub(ahead.since.elapsed())
        })
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Load { current, next, at_ms, fades_in, .. } => {
                self.finish_fade();
                if !self.go_on(&current, next.as_ref(), at_ms, fades_in) {
                    self.load(&current, next, at_ms, fades_in);
                }
            }
            Command::SetNext(next) => {
                self.withdrawn.extend(self.next.take());
                // It keeps the current song.
                self.mpv.command(&["playlist-clear"]);
                if self.current.is_some() {
                    self.append(next, None);
                }
                self.is_next_told = false;
                if self.ahead.is_none() {
                    self.tell_next();
                }
            }
            Command::Seek { ms } if self.ahead.is_some() => self.seek_back(ms),
            Command::Seek { ms } => match &mut self.current {
                Some(current) if !current.sounding => current.seek = Some(ms),
                Some(_) => self.seek(ms),
                None => {}
            },
            Command::Stop => {
                self.let_go();
                self.stop();
            }
            Command::FadeOut => self.fade_out(),
            Command::Volume { level, muted } => {
                let percent = level.clamp(0.0, 1.0) * 100.0;
                self.mpv.command(&["set", "volume", &percent.to_string()]);
                self.mpv.command(&["set", "mute", if muted { "yes" } else { "no" }]);
            }
        }
    }

    /// With the song that is open since the Pause. `false` when there is none, or when it does not get to the place at
    /// once: then it is loaded.
    fn go_on(&mut self, item: &Item, next: Option<&Item>, at_ms: u64, fades_in: bool) -> bool {
        let is_right = |Entry { item: kept, address, .. }: &Entry| {
            kept.media.song() == item.media.song()
                && kept.gain_db.to_bits() == item.gain_db.to_bits()
                && !self.mpv.songs.is_broken(*address)
        };
        // The beginning of a song needs what `load` does for it.
        let can = at_ms > 0 && self.kept.as_ref().is_some_and(|kept| is_right(&kept.entry));
        if !can || self.mpv.words("current-ao").is_none() {
            self.let_go();
            return false;
        }
        self.remove_start();
        if fades_in {
            self.mpv.command(&["af", "add", &self.fade_in(at_ms)]);
        }
        self.mpv.seek(at_ms);
        let begun = Instant::now();
        // Its level and the output come back only at the new place, or a piece from before the Pause could be heard.
        while self.kept.is_some() {
            match self.mpv.wait(FADE_STEP) {
                // The new filter alone may tell this too, still at the old place.
                Happened::Sounding if !self.mpv.is_seeking() => break,
                _ if begun.elapsed() > self.longest_way => self.let_go(),
                happened => self.happened(&happened),
            }
        }
        let Some(Kept { entry, next: followed, .. }) = self.kept.take() else { return false };
        self.mpv.command(&["set", "keep-open", "no"]);
        self.mpv.fade_to(1.0);
        self.mpv.command(&["set", "pause", "no"]);
        let entry = Entry { item: item.clone(), ..entry };
        let due = Instant::now();
        self.current =
            Some(Current { entry, started: true, sounding: false, ms: at_ms, due, seek: None, trim: None });
        let address = next.and_then(|next| self.read_ahead(next, followed.as_ref()));
        self.append(next.cloned(), address);
        self.sounding();
        true
    }

    fn load(&mut self, item: &Item, next: Option<Item>, at_ms: u64, fades_in: bool) {
        // While something plays, the output is awake. In the middle of a song nobody hears what is left out.
        let before = self.silence && self.current.is_none() && at_ms == 0;
        let next_one = self.next.as_ref().filter(|_| self.ahead.is_none());
        let address = self.read_ahead(item, next_one).filter(|_| at_ms == 0);
        self.forget(address);
        let Some(entry) = self.add(item, address, "replace", at_ms, Extra { before, fades_in }) else {
            self.stop();
            return (self.tell)(Event::Failed { start: item.start, ms: at_ms, reason: Reason::Unplayable });
        };
        let due = Instant::now();
        self.current =
            Some(Current { entry, started: false, sounding: false, ms: at_ms, due, seek: None, trim: None });
        self.append(next, None);
    }

    /// The address under which libmpv has read this song ahead, when it is the `next` one. It goes on with that when it is
    /// told to load the same address, and need not ask for the song again.
    fn read_ahead(&self, item: &Item, next: Option<&Entry>) -> Option<StartId> {
        let (current, next) = (self.current.as_ref()?, next?);
        let is_same = item.media.song().is_some_and(|song| next.item.media.song() == Some(song));
        // libmpv reads ahead with the options of the current song, and a FLAC has one of its own for seeks. After another
        // format it would lack that, and another format after a FLAC would have it.
        let has_options = is_flac(&*current.entry.item.media) == is_flac(&*item.media);
        (is_same && has_options && !self.mpv.songs.is_broken(next.address)).then_some(next.address)
    }

    /// In the song that is still heard, although libmpv is through with it.
    fn seek_back(&mut self, ms: u64) {
        let (Some(current), Some(ahead)) = (&self.current, &self.ahead) else { return };
        let is_right = self.is_next_told && !ahead.is_withdrawn;
        let next = if is_right { Some(&ahead.entry) } else { self.next.as_ref() };
        let (item, next, is_next_told) =
            (current.entry.item.clone(), next.map(|next| next.item.clone()), self.is_next_told);
        self.load(&item, next, ms, false);
        if !is_next_told {
            self.tell_next();
        }
    }

    fn tell_next(&mut self) {
        self.is_next_told = true;
        (self.tell)(Event::NextIs(self.next.as_ref().map(|next| next.item.start)));
    }

    /// What comes after the song that libmpv is at. `address` as in `add`.
    fn append(&mut self, next: Option<Item>, address: Option<StartId>) {
        // The last song may be over in libmpv already, while its end is not known here. A plain `append` would then wait
        // for a start that nobody gives.
        self.next = next.and_then(|item| self.add(&item, address, "append-play", 0, Extra::default()));
    }

    /// Puts it at the end of libmpv's playlist. `address` is one that libmpv
    /// knows already.
    fn add(
        &self,
        item: &Item,
        address: Option<StartId>,
        how: &str,
        at_ms: u64,
        Extra { before, fades_in }: Extra,
    ) -> Option<Entry> {
        let address = address.unwrap_or_else(|| {
            self.mpv.songs.add(item.start, item.media.clone());
            item.start
        });
        // As a filter it belongs to the samples of this song. libmpv's own `volume-gain` works on what the sound output
        // has not played yet as well, and so would change the end of the song before.
        let mut filter = format!("lavfi=[volume=volume={}dB:precision=float]", item.gain_db);
        #[allow(clippy::cast_precision_loss)]
        let seconds = at_ms as f64 / 1000.0;
        if fades_in {
            filter += &format!(",{}", self.fade_in(at_ms));
        }
        if before {
            // The song itself keeps its times: the silence comes before 0.
            let ms = SILENCE * 1000.0;
            filter += &format!(",{SILENCE_BEFORE}:lavfi=[adelay={ms}:all=1,asetpts=PTS-{SILENCE}/TB]");
        }
        // With its length, because of the commas in it.
        let mut options = format!("af=%{}%{filter}", filter.len());
        // A start of 0 is a seek to libmpv too, which would throw away the end of the song before: what the sound output
        // has not played yet, about a quarter of a second.
        if is_flac(&*item.media) {
            // By the file's own table. Without this FFmpeg tries places until one fits, and each try is a new request.
            options += ",demuxer-lavf-o=fflags=+fastseek";
        }
        if at_ms > 0 {
            options += &format!(",start={seconds}");
        }
        if !self.mpv.command(&["loadfile", &stream::address(address), how, "-1", &options]) {
            return None;
        }
        let last = self.mpv.number("playlist-count")? - 1;
        Some(Entry { id: self.mpv.number(&format!("playlist/{last}/id"))?, item: item.clone(), address })
    }

    #[allow(clippy::cast_precision_loss)]
    fn fade_in(&self, at_ms: u64) -> String {
        let from = at_ms as f64 / 1000.0 + if self.silence { FADE_IN_AFTER } else { 0.0 };
        format!("{FADE_IN}:lavfi=[afade=t=in:st={from}:d={}]", FADE.as_secs_f64())
    }

    fn seek(&self, ms: u64) {
        self.remove_start();
        self.mpv.seek(ms);
    }

    /// What is only right at the start of a song, and would come again after every seek.
    fn remove_start(&self) {
        if self.silence {
            self.mpv.command(&["af", "remove", SILENCE_BEFORE]);
        }
        self.mpv.command(&["af", "remove", FADE_IN]);
    }

    /// As if stopped for everyone else. Only what sounds now goes on for a moment, and gets softer.
    fn fade_out(&mut self) {
        if self.fade.is_some() {
            return;
        }
        let heard =
            self.current.as_ref().filter(|current| current.sounding).map(|current| current.entry.clone());
        let is_still = self.mpv.is_waiting() || self.mpv.is_seeking();
        // Nothing follows any more. libmpv has read a song to its end 0.2 to 0.4 s before that is heard. As the last one it
        // would be over then, and libmpv takes no gain and no stop until all is played. So it keeps the song open.
        self.mpv.command(&["set", "keep-open", "yes"]);
        self.mpv.command(&["playlist-clear"]);
        // In the last 0.2 s of a song libmpv is at the next one already. That would be heard if the fade ran late, so there
        // it is silent at once.
        let is_at = self.mpv.number("playlist/0/id");
        let entry = heard.filter(|entry| is_at == Some(entry.id) && !is_still);
        let Some(entry) = entry else { return self.stop() };
        // Its stream stays open until the end of the fade.
        let next = self.next.take();
        self.empty();
        self.fade = Some(Fade { entry, next, since: Instant::now(), silent: None });
        self.fade_on();
    }

    /// On a busy computer the steps come late. It still goes to silence before it stops.
    fn fade_on(&mut self) {
        let Some(fade) = &mut self.fade else { return };
        if fade.silent.is_some_and(|silent| silent.elapsed() >= FADE_HEARD) {
            return self.end_fade();
        }
        let level = level_after(fade.since.elapsed());
        self.mpv.fade_to(level);
        if level <= 0.0 {
            fade.silent.get_or_insert_with(Instant::now);
        }
    }

    /// Waits until it is silent, about 0.2 s after the Pause. Cut off on its way down it would click.
    fn finish_fade(&mut self) {
        while self.fade.is_some() {
            match self.mpv.wait(FADE_STEP) {
                Happened::Nothing => self.fade_on(),
                // Does not come: nobody tells libmpv to quit while the player lives.
                Happened::Shutdown => self.end_fade(),
                happened => self.happened(&happened),
            }
        }
    }

    /// Silent now. The song stays open for a while.
    fn end_fade(&mut self) {
        let Some(fade) = self.fade.take() else { return };
        if self.mpv.flag("eof-reached") || fade.entry.item.media.song().is_none() {
            return self.close(fade.entry.id);
        }
        self.mpv.command(&["set", "pause", "yes"]);
        self.kept = Some(Kept { entry: fade.entry, next: fade.next, until: Instant::now() + KEPT });
    }

    /// What libmpv has open since a Pause.
    fn left(&self) -> Option<i64> {
        let fading = self.fade.as_ref().map(|fade| fade.entry.id);
        fading.or(self.kept.as_ref().map(|kept| kept.entry.id))
    }

    /// Nothing is left of the last Pause.
    fn let_go(&mut self) {
        if let Some(id) = self.left() {
            (self.fade, self.kept) = (None, None);
            self.close(id);
        }
    }

    /// The next song has its full level again. That may come only after the end of this one, or a piece of it would sound
    /// at full level.
    fn close(&mut self, id: i64) {
        self.stop();
        let begun = Instant::now();
        while begun.elapsed() < LONGEST_STOP {
            match self.mpv.wait(FADE_STEP) {
                Happened::Over { entry, .. } if entry == id => break,
                _ => {}
            }
        }
        self.sound_again();
    }

    fn sound_again(&self) {
        self.mpv.fade_to(1.0);
        self.mpv.command(&["set", "pause", "no"]);
    }

    /// Empties libmpv too.
    fn stop(&mut self) {
        self.forget(None);
        self.mpv.command(&["stop"]);
        self.mpv.command(&["set", "keep-open", "no"]);
    }

    fn forget(&mut self, but: Option<StartId>) {
        self.empty();
        self.mpv.songs.keep(|address| Some(address) == but);
    }

    fn empty(&mut self) {
        self.current = None;
        self.ahead = None;
        self.next = None;
        self.is_next_told = true;
        self.withdrawn.clear();
    }

    fn happened(&mut self, happened: &Happened) {
        match *happened {
            Happened::Started(id) => match &mut self.current {
                Some(current) if id == current.entry.id => current.started = true,
                _ => self.went_on(id),
            },
            // The song was over before the fade, or cannot be kept.
            Happened::Over { entry, .. } if self.left() == Some(entry) => {
                (self.fade, self.kept) = (None, None);
                self.stop();
                self.sound_again();
            }
            Happened::Over { entry, reason, error } => {
                if self.ahead.as_ref().is_some_and(|ahead| ahead.entry.id == entry) {
                    self.turn_to_ahead();
                }
                if self.current.as_ref().is_some_and(|current| current.entry.id == entry) {
                    self.over(reason, error);
                }
            }
            Happened::Sounding => match (&mut self.ahead, &self.current) {
                (Some(ahead), _) => ahead.ready = true,
                (None, Some(current)) if current.started => self.sounding(),
                _ => {}
            },
            _ => {}
        }
    }

    fn sounding(&mut self) {
        let Some(current) = &mut self.current else { return };
        let first = !std::mem::replace(&mut current.sounding, true);
        if first || current.trim.is_some() {
            current.trim = Some(Instant::now() + TRIM_AFTER);
        }
        let (start, seek) = (current.entry.item.start, current.seek.take());
        if let Some(ms) = seek {
            self.seek(ms);
        }
        if first {
            (self.tell)(Event::Sounding(start));
        }
        self.tell_place(true);
    }

    fn went_on(&mut self, id: i64) {
        // The one before was so short that all of it still waits in the sound output.
        self.turn_to_ahead();
        let known = self.next.iter().chain(&self.withdrawn).find(|entry| entry.id == id).cloned();
        let (Some(entry), Some(_)) = (known, &self.current) else { return };
        let is_withdrawn = self.next.as_ref().is_none_or(|next| next.id != id);
        if !is_withdrawn {
            self.next = None;
        }
        self.withdrawn.clear();
        self.ahead = Some(Ahead { entry, is_withdrawn, since: Instant::now(), ready: false });
    }

    /// Now it is heard.
    fn turn_to_ahead(&mut self) {
        let (Some(from), Some(ahead)) = (&self.current, self.ahead.take()) else { return };
        let (from, to, address) = (from.entry.item.start, ahead.entry.item.start, ahead.entry.address);
        self.current = Some(Current {
            entry: ahead.entry,
            started: true,
            sounding: false,
            ms: 0,
            due: Instant::now(),
            trim: None,
            seek: None,
        });
        let next = self.next.as_ref().map(|next| next.address);
        self.mpv.songs.keep(|kept| kept == address || Some(kept) == next);
        (self.tell)(Event::Advanced { from, to });
        if !self.is_next_told {
            self.tell_next();
        }
        if ahead.ready {
            self.sounding();
        }
    }

    fn over(&mut self, reason: c_int, error: c_int) {
        let Some(current) = &self.current else { return };
        let (start, ms, address) = (current.entry.item.start, current.ms, current.entry.address);
        let reason = match reason {
            sys::END_EOF | sys::END_ERROR if self.mpv.songs.is_broken(address) => Reason::Broken,
            sys::END_ERROR if error == sys::ERROR_AO_INIT_FAILED => Reason::NoOutput,
            sys::END_ERROR => Reason::Unplayable,
            // libmpv goes on by itself, and `Started` tells to what.
            sys::END_EOF if self.next.is_some() => return,
            sys::END_EOF => {
                self.stop();
                return (self.tell)(Event::Ended(start));
            }
            _ => return,
        };
        // Otherwise libmpv would go on with the next song.
        self.stop();
        (self.tell)(Event::Failed { start, ms, reason });
    }

    fn tell_place(&mut self, now: bool) {
        // libmpv's place is in the song ahead.
        let is_ahead = self.ahead.is_some();
        let Some(current) = self.current.as_mut().filter(|current| current.sounding && !is_ahead) else {
            return;
        };
        if !now && Instant::now() < current.due {
            return;
        }
        if self.mpv.is_waiting() {
            current.due = Instant::now() + PLACE_EVERY / 4;
            return (self.tell)(Event::Waiting(current.entry.item.start));
        }
        if self.mpv.is_seeking() {
            current.due = Instant::now() + PLACE_EVERY / 20;
            return;
        }
        let place = self.mpv.place();
        // Also without an answer: the next question is due in a second, not at once.
        let wait = place.filter(|place| *place < 0.0).map_or(PLACE_EVERY, |place| {
            Duration::from_secs_f64(-place).clamp(Duration::from_millis(1), PLACE_EVERY)
        });
        current.due = Instant::now() + wait;
        if let Some(place) = place.filter(|place| *place >= 0.0) {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let ms = (place * 1000.0).round() as u64;
            current.ms = ms;
            (self.tell)(Event::Place { start: current.entry.item.start, ms });
            // Every second, because libmpv looks at the option only while it reads. Not at the join of two songs.
            if ms >= 1_000 {
                self.freed += 1;
                self.mpv.free_old_songs(self.freed);
            }
            if current.trim.is_some_and(|trim| Instant::now() >= trim) {
                current.trim = None;
                give_back_freed_memory();
            }
        }
    }
}

/// glibc keeps freed memory for the thread that asked for it, and libmpv has new threads for every song. So after some
/// songs far more is kept than used. Takes some milliseconds.
fn give_back_freed_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: no preconditions.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// The table in a FLAC file says where to start in the middle. Other formats only guess with theirs.
fn is_flac(media: &dyn Media) -> bool {
    media.suffix() == Some("flac")
}

/// Without null characters, which no text here has.
fn text(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use segno_client::player::{Media, StartId, Stream, Why};
    use std::{
        io,
        process::{Command as Process, Stdio},
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    /// Its bytes, its name, and how often it was opened.
    struct Memory(Arc<Vec<u8>>, Option<String>, Arc<AtomicUsize>);
    /// Its bytes, its place, and whether it breaks off after three quarters.
    struct Reader(Arc<Vec<u8>>, usize, bool);
    impl Media for Memory {
        fn open(&self) -> Box<dyn Stream> {
            let is_first = self.2.fetch_add(1, Ordering::Relaxed) == 0;
            let breaks = is_first && self.1.as_deref() == Some("breaks");
            Box::new(Reader(self.0.clone(), 0, breaks))
        }
        fn song(&self) -> Option<&str> {
            self.1.as_deref()
        }
    }
    impl Stream for Reader {
        fn size(&mut self) -> Option<u64> {
            Some(self.0.len() as u64)
        }
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let end = if self.2 { self.0.len() / 4 * 3 } else { self.0.len() };
            let read = end.saturating_sub(self.1).min(buffer.len());
            if self.2 && read == 0 {
                return Err(io::ErrorKind::ConnectionReset.into());
            }
            buffer[..read].copy_from_slice(&self.0[self.1..self.1 + read]);
            self.1 += read;
            Ok(read)
        }
        fn seek(&mut self, to: u64) -> io::Result<()> {
            self.1 = to as usize;
            Ok(())
        }
        fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
            Arc::new(|| {})
        }
    }
    fn sine(seconds: u32) -> Arc<Vec<u8>> {
        let source = format!("sine=duration={seconds}");
        let out = Process::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", &source, "-f", "flac", "-"])
            .stdout(Stdio::piped())
            .output()
            .unwrap()
            .stdout;
        Arc::new(out)
    }

    fn item(start: u64) -> Item {
        Item { start: StartId(start), media: Arc::new(Memory(sine(1), None, Arc::default())), gain_db: 0.0 }
    }

    fn engine() -> (Engine, mpsc::Receiver<Event>, mpsc::Sender<Input>) {
        // SAFETY: a constant text.
        unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
        let ((keep, inputs), (tell, told)) = (mpsc::channel(), mpsc::channel());
        let engine = Engine {
            mpv: Arc::new(Mpv::new("test", &Output::Silent).unwrap()),
            inputs,
            tell: Box::new(move |event| drop(tell.send(event))),
            current: None,
            ahead: None,
            next: None,
            is_next_told: true,
            withdrawn: Vec::new(),
            fade: None,
            kept: None,
            longest_way: LONGEST_WAY,
            silence: false,
            freed: 0,
        };
        (engine, told, keep)
    }

    fn turn_until(engine: &mut Engine, is_so: impl Fn(&Engine) -> bool) {
        let begun = Instant::now();
        while !is_so(engine) {
            assert!(begun.elapsed() < Duration::from_secs(5), "it does not come");
            assert!(engine.turn());
        }
    }

    fn sounds(engine: &Engine) -> bool {
        engine.current.as_ref().is_some_and(|current| current.sounding)
    }

    fn level(engine: &Engine) -> f64 {
        10_f64.powf(engine.mpv.seconds("volume-gain").unwrap() / 20.0)
    }

    fn load(start: u64, next: Option<u64>, at_ms: u64, fades_in: bool) -> Command {
        Command::Load { current: item(start), next: next.map(item), at_ms, fades_in, why: Why::Pressed }
    }

    /// REQ-SND-08.
    #[test]
    fn a_fade_out_goes_down_to_silence_and_says_nothing() {
        let (mut engine, told, _keep) = engine();
        engine.command(load(1, Some(2), 0, false));
        turn_until(&mut engine, sounds);
        while told.try_recv().is_ok() {}
        let begun = Instant::now();
        engine.command(Command::FadeOut);
        assert!(engine.current.is_none(), "empty for the core");
        let mut levels = vec![level(&engine)];
        while engine.fade.is_some() {
            assert!(engine.turn());
            // At the end the level is back, for the next song.
            levels.extend(engine.fade.as_ref().map(|_| level(&engine)));
        }
        let took = begun.elapsed();
        assert!(took >= FADE + FADE_HEARD, "{took:?}");
        // How many steps there are depends on how busy the computer is.
        assert!(levels.is_sorted_by(|before, after| before >= after), "{levels:?}");
        assert!(*levels.last().unwrap() < 0.001, "{levels:?}");
        assert!((level(&engine) - 1.0).abs() < 1e-9);
        assert_eq!(engine.mpv.number("playlist-count"), Some(0));
        assert_eq!(told.try_iter().collect::<Vec<_>>(), []);
    }

    #[test]
    fn a_fade_out_goes_down_evenly() {
        for (gone, expected) in [(0, 1.0), (30, 0.8), (75, 0.5), (150, 0.0), (900, 0.0)] {
            assert!((level_after(Duration::from_millis(gone)) - expected).abs() < 1e-9, "{gone}");
        }
    }

    /// Resume right after Pause waits for the silence, lost headphones do not.
    #[test]
    fn a_load_or_stop_ends_the_fade_out() {
        let (mut engine, told, _keep) = engine();
        for (start, second) in
            [(1, load(2, None, 300, true)), (3, load(4, None, 0, false)), (5, Command::Stop)]
        {
            engine.command(load(start, None, 0, false));
            turn_until(&mut engine, sounds);
            engine.command(Command::FadeOut);
            assert!(engine.fade.is_some());
            while told.try_recv().is_ok() {}
            let is_load = matches!(second, Command::Load { .. });
            let fade = engine.fade.as_mut().unwrap();
            if !is_load {
                // A fade that takes a minute, so that waiting for it shows on any computer.
                fade.since += Duration::from_secs(60);
            }
            let (since, begun) = (fade.since, Instant::now());
            engine.command(second);
            if is_load {
                assert!(since.elapsed() >= FADE + FADE_HEARD);
            } else {
                assert!(begun.elapsed() < Duration::from_secs(30));
            }
            assert!(engine.fade.is_none() && (level(&engine) - 1.0).abs() < 1e-9);
            if is_load {
                turn_until(&mut engine, sounds);
                assert_eq!(told.try_recv(), Ok(Event::Sounding(StartId(start + 1))));
            } else {
                assert_eq!(engine.mpv.number("playlist-count"), Some(0));
            }
        }
    }

    /// REQ-SND-10.
    #[test]
    fn a_resume_goes_on_with_the_open_song() {
        let (mut engine, told, _keep) = engine();
        let (bytes, opened) = (sine(20), Arc::new(AtomicUsize::new(0)));
        let song = |start, name: &str, gain_db| {
            let media = Memory(bytes.clone(), Some(name.to_owned()), opened.clone());
            Item { start: StartId(start), media: Arc::new(media), gain_db }
        };
        let pause = |engine: &mut Engine| {
            engine.command(Command::Load {
                current: song(1, "a", -3.0),
                next: None,
                at_ms: 9_000,
                fades_in: false,
                why: Why::Pressed,
            });
            turn_until(engine, sounds);
            engine.command(Command::FadeOut);
            turn_until(engine, |engine| engine.fade.is_none());
            assert!(engine.kept.is_some() && engine.current.is_none());
            assert!(engine.mpv.flag("pause") && level(engine) < 0.001);
            while told.try_recv().is_ok() {}
            opened.swap(0, Ordering::Relaxed);
            engine.mpv.number("playlist/0/id").unwrap()
        };
        let is_ready = |engine: &Engine| {
            assert!(engine.kept.is_none());
            assert!(!engine.mpv.flag("pause") && (level(engine) - 1.0).abs() < 1e-9);
            assert_eq!(engine.mpv.words("keep-open").as_deref(), Some("no"));
        };

        // A busy computer may stand still for a moment.
        engine.longest_way = Duration::from_secs(4);
        // Also to a place that another device went to meanwhile, before and behind.
        for at_ms in [9_010, 3_000, 15_000] {
            let id = pause(&mut engine);
            let next = Memory(bytes.clone(), Some("b".into()), Arc::default());
            let next = Some(Item { start: StartId(3), media: Arc::new(next), gain_db: 0.0 });
            engine.command(Command::Load {
                current: song(2, "a", -3.0),
                next,
                at_ms,
                fades_in: true,
                why: Why::Pressed,
            });
            is_ready(&engine);
            assert_eq!(opened.load(Ordering::Relaxed), 0, "{at_ms}: not loaded again");
            assert_eq!(engine.mpv.number("playlist/0/id"), Some(id), "the same one");
            assert_eq!(engine.mpv.number("playlist-count"), Some(2));
            assert_eq!(told.try_recv(), Ok(Event::Sounding(StartId(2))));
            let Ok(Event::Place { start: StartId(2), ms }) = told.try_recv() else { panic!("no place") };
            assert!((at_ms.saturating_sub(50)..at_ms + 2_000).contains(&ms), "{at_ms}: {ms}");
            engine.command(Command::Stop);
        }

        // Everything else loads as always.
        let others = [
            ("another song", "b", -3.0, 9_000),
            ("another gain", "a", -4.0, 9_000),
            ("the beginning", "a", -3.0, 0),
        ];
        for (what, name, gain_db, at_ms) in others {
            let id = pause(&mut engine);
            let current = song(2, name, gain_db);
            engine.command(Command::Load {
                current,
                next: None,
                at_ms,
                fades_in: at_ms > 0,
                why: Why::Pressed,
            });
            is_ready(&engine);
            turn_until(&mut engine, sounds);
            assert_ne!(engine.mpv.number("playlist/0/id"), Some(id), "{what}");
            assert_eq!(opened.load(Ordering::Relaxed), 1, "{what}");
        }

        // Sleep, lost headphones, sign-out.
        pause(&mut engine);
        engine.command(Command::Stop);
        is_ready(&engine);
        assert_eq!(engine.mpv.number("playlist-count"), Some(0));

        pause(&mut engine);
        engine.kept.as_mut().unwrap().until = Instant::now();
        assert!(engine.turn());
        is_ready(&engine);
        assert_eq!(engine.mpv.number("playlist-count"), Some(0), "its time is over");

        // libmpv gave it up by itself, as without a sound output.
        pause(&mut engine);
        engine.mpv.command(&["stop"]);
        turn_until(&mut engine, |engine| engine.kept.is_none());
        is_ready(&engine);
        assert_eq!(told.try_iter().collect::<Vec<_>>(), []);
    }

    /// REQ-SND-10.
    #[test]
    fn a_resume_after_the_stream_broke_loads_the_song_again() {
        let (mut engine, _told, _keep) = engine();
        let opened = Arc::new(AtomicUsize::new(0));
        let media = Arc::new(Memory(sine(20), Some("breaks".to_owned()), opened.clone()));
        let load = |start, at_ms| {
            let current = Item { start: StartId(start), media: media.clone(), gain_db: 0.0 };
            Command::Load { current, next: None, at_ms, fades_in: false, why: Why::Pressed }
        };
        engine.command(load(1, 3_000));
        turn_until(&mut engine, sounds);
        turn_until(&mut engine, |engine| engine.mpv.songs.is_broken(StartId(1)));
        engine.command(Command::FadeOut);
        turn_until(&mut engine, |engine| engine.kept.is_some());
        engine.command(load(2, 3_000));
        turn_until(&mut engine, sounds);
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        assert!(!engine.mpv.songs.is_broken(StartId(2)));
    }

    /// REQ-SND-04, 10: a slow connection is not heard at the join after a Resume either.
    #[test]
    fn a_next_song_stays_read_ahead_over_a_pause() {
        let (mut engine, told, _keep) = engine();
        // A busy computer may stand still for a moment.
        engine.longest_way = Duration::from_secs(4);
        let (first, second) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let bytes = sine(10);
        let load = |start, at_ms| {
            let song = |start, name: &str, opened: &Arc<AtomicUsize>| {
                let media = Memory(bytes.clone(), Some(name.to_owned()), opened.clone());
                Item { start: StartId(start), media: Arc::new(media), gain_db: 0.0 }
            };
            let next = Some(song(start + 1, "b", &second));
            Command::Load {
                current: song(start, "a", &first),
                next,
                at_ms,
                fades_in: at_ms > 0,
                why: Why::Pressed,
            }
        };
        engine.command(load(1, 0));
        turn_until(&mut engine, |engine| sounds(engine) && second.load(Ordering::Relaxed) == 1);
        // Twice, as the second time its address is an older one.
        for start in [3, 5] {
            engine.command(Command::FadeOut);
            turn_until(&mut engine, |engine| engine.kept.is_some());
            engine.command(load(start, 8_500));
            assert!(sounds(&engine));
        }
        while told.try_recv().is_ok() {}
        turn_until(&mut engine, |engine| {
            engine
                .current
                .as_ref()
                .is_some_and(|current| current.entry.item.start == StartId(6) && current.sounding)
        });
        assert!(told.try_iter().any(|event| event == Event::Advanced { from: StartId(5), to: StartId(6) }));
        assert_eq!((first.load(Ordering::Relaxed), second.load(Ordering::Relaxed)), (1, 1));
    }

    /// However late the fade runs: libmpv has only the song that is heard, or nothing.
    #[test]
    fn a_fade_out_never_reaches_the_next_song() {
        let (mut engine, told, _keep) = engine();
        type Moment = fn(&Engine) -> bool;
        let moments: [(&str, Moment); 4] = [
            ("in the song", sounds),
            // The player may not know it yet.
            ("libmpv turned to the next", |engine| engine.mpv.number("playlist-playing-pos") == Some(1)),
            ("the player knows", |engine| engine.ahead.is_some()),
            ("its first samples wait", |engine| engine.ahead.as_ref().is_some_and(|ahead| ahead.ready)),
        ];
        for (name, moment) in moments {
            engine.command(load(1, Some(2), 0, false));
            turn_until(&mut engine, sounds);
            let (begun, first) = (Instant::now(), engine.current.as_ref().unwrap().entry.id);
            while !moment(&engine) {
                assert!(begun.elapsed() < Duration::from_secs(5), "{name}");
                if !name.starts_with("libmpv") {
                    let happened = engine.mpv.wait(Duration::from_millis(1));
                    engine.happened(&happened);
                }
            }
            while told.try_recv().is_ok() {}
            engine.command(Command::FadeOut);
            assert_eq!(
                engine.fade.as_ref().map(|fade| fade.entry.id),
                (name == "in the song").then_some(first),
                "{name}"
            );
            // Until the song is over, as on a computer that stands still.
            if engine.fade.is_some() {
                assert_eq!(engine.mpv.number("playlist-count"), Some(1), "{name}");
                // Still open then, so libmpv took every step and takes the stop.
                let begun = Instant::now();
                while !engine.mpv.flag("eof-reached") {
                    assert!(begun.elapsed() < Duration::from_secs(5), "{name}");
                    thread::sleep(Duration::from_millis(10));
                }
            }
            turn_until(&mut engine, |engine| engine.fade.is_none());
            assert_eq!(engine.mpv.number("playlist-count"), Some(0), "{name}");
            assert!((level(&engine) - 1.0).abs() < 1e-9, "{name}");
            assert_eq!(engine.mpv.words("keep-open").as_deref(), Some("no"), "{name}");
            assert_eq!(told.try_iter().collect::<Vec<_>>(), [], "{name}");
        }
    }

    /// The filter is silent before the place where the song came up.
    #[test]
    fn a_seek_takes_the_fade_in_away() {
        let (mut engine, _told, _keep) = engine();
        engine.command(load(1, None, 500, true));
        turn_until(&mut engine, sounds);
        let has_fade = |engine: &Engine| engine.mpv.words("af").unwrap().contains("afade");
        assert!(has_fade(&engine));
        engine.command(Command::Seek { ms: 100 });
        assert!(!has_fade(&engine));
    }

    /// What is told after `commands` in the tail of song 1, until all is over: libmpv is at song 2 already, and the end of
    /// song 1 is still heard. No clock is in it, so it is the same on a busy computer. Also how long song 1 was heard.
    fn told_in_the_tail(commands: Vec<Command>) -> (Vec<Event>, Duration) {
        let (mut engine, told, _keep) = engine();
        engine.command(load(1, Some(2), 0, false));
        let begun = Instant::now();
        while engine.ahead.is_none() {
            assert!(begun.elapsed() < Duration::from_secs(5), "libmpv did not turn to it");
            let happened = engine.mpv.wait(Duration::from_secs(1));
            engine.happened(&happened);
        }
        while told.try_recv().is_ok() {}
        commands.into_iter().for_each(|command| engine.command(command));
        let (sent, mut heard) = (Instant::now(), None);
        let mut events = vec![];
        while !matches!(events.last(), Some(Event::Ended(_))) {
            assert!(begun.elapsed() < Duration::from_secs(60), "{events:?}");
            assert!(engine.turn());
            events.extend(told.try_iter().filter(|event| !matches!(event, Event::Place { .. })));
            if events.iter().any(|event| matches!(event, Event::Advanced { .. })) {
                heard.get_or_insert_with(|| sent.elapsed());
            }
        }
        (events, heard.unwrap())
    }

    fn advanced(from: u64, to: u64) -> Event {
        Event::Advanced { from: StartId(from), to: StartId(to) }
    }

    fn sounding(start: u64) -> Event {
        Event::Sounding(StartId(start))
    }

    #[test]
    fn a_seek_in_the_tail_stays_in_the_song() {
        let (told, heard) = told_in_the_tail(vec![Command::Seek { ms: 500 }]);
        assert_eq!(told, [sounding(1), advanced(1, 2), sounding(2), Event::Ended(StartId(2))]);
        // The tail alone is a quarter of a second at most.
        assert!(heard > Duration::from_millis(400), "{heard:?}");
    }

    /// libmpv is in the old next song already. It is told as what it is, and the new one after it.
    #[test]
    fn another_next_song_in_the_tail_follows_what_is_told() {
        let (told, _) = told_in_the_tail(vec![Command::SetNext(None)]);
        assert_eq!(told, [advanced(1, 2), Event::NextIs(None), sounding(2), Event::Ended(StartId(2))]);
        let (told, _) = told_in_the_tail(vec![Command::SetNext(Some(item(3)))]);
        let (next, end) = (Event::NextIs(Some(StartId(3))), Event::Ended(StartId(3)));
        assert_eq!(told, [advanced(1, 2), next, sounding(2), advanced(2, 3), sounding(3), end]);
    }

    /// And a seek after that knows only the new one.
    #[test]
    fn a_seek_in_the_tail_keeps_the_new_next_song() {
        let (told, _) = told_in_the_tail(vec![Command::SetNext(Some(item(3))), Command::Seek { ms: 500 }]);
        let (next, end) = (Event::NextIs(Some(StartId(3))), Event::Ended(StartId(3)));
        assert_eq!(told, [next, sounding(1), advanced(1, 3), sounding(3), end]);
    }

    /// The next song was replaced when libmpv had turned to it already, but nobody here knew yet. A seek in the tail must
    /// not bring the old one back.
    #[test]
    fn a_seek_in_the_tail_does_not_bring_a_withdrawn_song_back() {
        let (mut engine, _told, _keep) = engine();
        engine.command(Command::Load {
            current: item(1),
            next: Some(item(2)),
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        let second = engine.next.as_ref().unwrap().id;
        while !engine.current.as_ref().unwrap().sounding {
            let happened = engine.mpv.wait(Duration::from_secs(1));
            engine.happened(&happened);
        }
        while engine.mpv.number("playlist-playing-pos") != Some(1) {
            thread::sleep(Duration::from_millis(1));
        }
        engine.command(Command::SetNext(Some(item(3))));
        let begun = Instant::now();
        while engine.ahead.is_none() {
            assert!(begun.elapsed() < Duration::from_secs(5), "libmpv did not turn to it");
            let happened = engine.mpv.wait(Duration::from_secs(1));
            engine.happened(&happened);
        }
        assert_eq!(engine.ahead.as_ref().unwrap().entry.id, second);
        engine.command(Command::Seek { ms: 500 });
        assert_eq!(engine.next.as_ref().map(|next| next.item.start.0), Some(3), "what NextIs said");
    }

    /// A tone that rises, so that a missing or doubled sample shows anywhere. As a FLAC, and its samples.
    fn rising(seconds: u32) -> (Arc<Vec<u8>>, Vec<f32>) {
        let ffmpeg = |arguments: &[&str], input: &[u8]| {
            let mut ffmpeg = Process::new("ffmpeg")
                .args(["-v", "error"])
                .args(arguments)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let (mut to, input) = (ffmpeg.stdin.take().unwrap(), input.to_vec());
            // Without an input ffmpeg may be over before it takes this.
            let writer = thread::spawn(move || drop(io::Write::write_all(&mut to, &input)));
            let output = ffmpeg.wait_with_output().unwrap().stdout;
            writer.join().unwrap();
            output
        };
        let source = format!("aevalsrc=0.3*sin(2*PI*(200+100*t)*t):s=44100:d={seconds}");
        let song = ffmpeg(&["-f", "lavfi", "-i", &source, "-ac", "2", "-f", "flac", "-"], &[]);
        let samples = ffmpeg(&["-i", "-", "-f", "f32le", "-"], &song);
        (Arc::new(song), floats(&samples))
    }

    fn floats(bytes: &[u8]) -> Vec<f32> {
        bytes.as_chunks().0.iter().map(|value| f32::from_le_bytes(*value)).collect()
    }

    /// Its second half comes only when it may go on.
    struct Held(Memory, Arc<AtomicBool>);
    struct HeldReader(Box<dyn Stream>, u64, Arc<AtomicBool>);
    impl Media for Held {
        fn open(&self) -> Box<dyn Stream> {
            Box::new(HeldReader(self.0.open(), self.0.0.len() as u64 / 2, self.1.clone()))
        }
        fn song(&self) -> Option<&str> {
            self.0.song()
        }
    }
    impl Stream for HeldReader {
        fn size(&mut self) -> Option<u64> {
            self.0.size()
        }
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            while self.1 == 0 && !self.2.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(1));
            }
            let most = if self.1 == 0 { usize::MAX } else { self.1 as usize };
            let most = most.min(buffer.len());
            let read = self.0.read(&mut buffer[..most])?;
            self.1 = self.1.saturating_sub(read as u64);
            Ok(read)
        }
        fn seek(&mut self, to: u64) -> io::Result<()> {
            self.0.seek(to)
        }
        fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
            let go_on = self.2.clone();
            Arc::new(move || go_on.store(true, Ordering::Relaxed))
        }
    }

    /// The first sample after Next is the first of the song that was read ahead, and its own gain holds from there.
    ///
    /// A file takes samples faster than a song is read ahead. So the first song waits in its middle, and libmpv is paused
    /// until the next one is there. A slow pipe in place of the file would not do: libmpv stands still while it writes, and
    /// may read ahead only seconds later.
    #[test]
    fn next_begins_with_the_first_sample() {
        let file = std::env::temp_dir().join(format!("segno-next-{}.pcm", std::process::id()));
        let ((first, before), (second, after)) = (rising(60), rising(2));
        let (mut engine, _told, _keep) = engine();
        let output = Output::File { path: file.clone(), rate: 44_100, silence: false, keeps: false };
        engine.mpv = Arc::new(Mpv::new("test", &output).unwrap());
        let song = |start, bytes: &Arc<Vec<u8>>, name: &str, gain_db| {
            let opened = Arc::<AtomicUsize>::default();
            let media = Arc::new(Memory(bytes.clone(), Some(name.into()), opened.clone()));
            (Item { start: StartId(start), media, gain_db }, opened)
        };
        let go_on = Arc::<AtomicBool>::default();
        let media = Held(Memory(first, Some("one".into()), Arc::default()), go_on.clone());
        let playing = Item { start: StartId(1), media: Arc::new(media), gain_db: 0.0 };
        let (ahead, opened) = song(2, &second, "two", 0.0);
        engine.command(Command::Load {
            current: playing,
            next: Some(ahead),
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        turn_until(&mut engine, sounds);
        // Some of it is played.
        turn_until(&mut engine, |_| std::fs::metadata(&file).is_ok_and(|file| file.len() > 0));
        engine.mpv.command(&["set", "pause", "yes"]);
        go_on.store(true, Ordering::Relaxed);
        turn_until(&mut engine, |_| opened.load(Ordering::Relaxed) == 1);
        let (pressed, again) = song(3, &second, "two", -6.0);
        engine.command(Command::Load {
            current: pressed,
            next: None,
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        engine.mpv.command(&["set", "pause", "no"]);
        turn_until(&mut engine, |engine| engine.current.is_none());
        assert_eq!(again.load(Ordering::Relaxed), 0, "it was read ahead");
        // Closes the file.
        drop(engine);
        let played = floats(&std::fs::read(&file).unwrap());
        // Windows may still look into it, for viruses.
        let _ = std::fs::remove_file(&file);
        let join = played.len() - after.len();
        assert!((1..before.len()).contains(&join), "the first song is cut off");
        let same = |played: &[f32], song: &[f32], gain: f32| {
            let differs = |(played, song): (&f32, &f32)| (played - song * gain).abs() > 1e-6;
            assert_eq!(played.iter().zip(song).position(differs), None, "first value that differs");
        };
        same(&played[..join], &before, 1.0);
        same(&played[join..], &after, 10_f32.powf(-6.0 / 20.0));
    }
}
