//! Drives `segno_core::machine::Machine` on tokio: bridges HTTP, WebSocket push, gapless audio playback,
//! queue song metadata, earlier queues, ratings, colours, and play outbox persistence.

use std::{
    collections::{BTreeSet, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, mpsc as blocking},
    time::Duration,
};

use segno_core::{
    api::{
        ActivationKind, CommandResponse, Live as CoreLive, LiveCommand, PlaybackAck, Queue as CoreQueue,
        QueueEntry, RepeatMode,
    },
    clock::Now as CoreNow,
    machine::{
        Effect as CoreEffect, EngineCommand, Event as CoreEvent, Machine as CoreMachine, PlaybackMode, Policy,
    },
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::mpsc,
    time::{self, Instant},
};

use crate::{
    api::{LiveView, Palette, QueueState, Repeat, Songs},
    client::{Account, Update},
    clock::{Clock, GapWatch},
    colour::{self, Colours, Showing},
    commands,
    files::Kept,
    http::{Code, Error, Http},
    library::{self, EarlierQueue, Library, Server, Versions},
    machine::{
        Facts, News, ReadId, Steady,
        adding::Adding,
        holder::Here,
        lane::{AddFailure, Notice, Outcome, Press, PressId, QueueList},
        link::{self, Connection, Link, Why},
        list::{self, Gain},
        live::Anchor,
    },
    media::SongMedia,
    outbox::PlayStore,
    player::{self, Command, Item, Player, Reason, StartId},
    push::{Incoming, Push},
    queues::Queues,
    ratings::{self, Ratings},
    songs::{self, QueueSongs, Read},
};

/// A timer this late means that the computer stood still.
const LATE_MS: u64 = 10_000;
/// Closing the push channel must not hold up quitting.
const CLOSE_TIMEOUT: Duration = Duration::from_millis(400);
/// Segno gets so long to take the place where playing ended (REQ-DSK-10).
const LET_GO_TIMEOUT: Duration = Duration::from_millis(1_500);
/// How long the end waits for ratings that Segno has not answered yet, within the time above.
const RATINGS_TIMEOUT: Duration = Duration::from_millis(500);
const SAVE_AFTER: Duration = Duration::from_secs(1);
/// After that the mistake comes back with every try.
const MOST_RESTARTS: u32 = 3;
/// Stop auto-skipping after this many consecutive unplayable tracks.
const MAX_CONSECUTIVE_UNPLAYABLE: usize = 5;

pub enum Input {
    Connect,
    Woke,
    Press(PressId, Press),
    Player(player::Event),
    Volume {
        level: f64,
        muted: bool,
    },
    Showing(Showing),
    Rate {
        album_id: String,
        rating: u8,
        was: u8,
    },
    /// A page was refused: the session is over.
    Unauthorized,
    /// The senders are told when everything is done.
    Sleep(blocking::Sender<()>),
    Quit(blocking::Sender<()>),
}

/// What an async HTTP request brought back.
enum Answer {
    Live(Result<Box<CoreLive>, Error>),
    Queue {
        queue_id: String,
        result: Result<Box<CoreQueue>, Error>,
    },
    Command {
        press_id: Option<PressId>,
        disliked_album: Option<String>,
        result: Result<CommandResponse, Error>,
    },
    Playback(Result<PlaybackAck, Error>),
    PlaysUploaded {
        upload_id: u64,
        result: Result<Vec<String>, Error>,
    },
    SongsRead {
        read: ReadId,
        ids: Result<Vec<String>, AddFailure>,
    },
    Songs(songs::Answer),
    Queues {
        changed: Option<Arc<[EarlierQueue]>>,
        etag: Option<String>,
    },
    NoQueues,
    Server(u64, Server),
    Palette {
        cover_id: String,
        palette: Result<Option<Palette>, ()>,
    },
    Rated {
        album_id: String,
        rating: Option<u8>,
    },
    Unauthorized,
}

#[derive(Debug, Serialize, Deserialize)]
struct Settings {
    volume: f64,
    muted: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { volume: 1.0, muted: false }
    }
}

/// Tracks the currently playing and gaplessly preloaded mpv items.
#[derive(Debug, Default)]
struct EngineTrack {
    next_start_id: u64,
    current: Option<(StartId, String /* song_id */, Gain)>,
    preloaded: Option<(StartId, String /* entry_id */, String /* song_id */, Gain)>,
    /// Set when mpv gaplessly advanced to `song_id` before `segno-core` emitted `PlayNow`.
    just_advanced_to: Option<String>,
    pos_ms: u64,
    pos_at: Steady,
    sounding: bool,
    consecutive_unplayable: usize,
    fade_next_stop: bool,
    local_start_press: bool,
}

impl EngineTrack {
    fn alloc_start(&mut self) -> StartId {
        self.next_start_id += 1;
        StartId(self.next_start_id)
    }

    fn clear(&mut self) {
        self.current = None;
        self.preloaded = None;
        self.just_advanced_to = None;
        self.sounding = false;
    }
}

struct Driver {
    http: Http,
    library: Library,
    settings: Kept<Settings>,
    save_at: Option<Instant>,
    colours: Colours,
    ratings: Ratings,
    songs: QueueSongs,
    queues: Queues,
    adding: Adding,
    play_store: PlayStore,
    device_id: String,
    policy: Policy,
    restarts: u32,
    player: Option<Box<dyn Player>>,
    engine: EngineTrack,
    online: bool,
    versions: Versions,
    server_reads: u64,
    sleeper: Option<blocking::Sender<()>>,
    pause_in_flight: usize,
    clock: Arc<dyn Clock>,
    link: Link,
    machine: CoreMachine,
    /// Last accepted desktop `LiveView` + its arrival timestamp for position anchoring.
    live_view: Option<(Arc<LiveView>, Steady)>,
    last_event_id: Option<String>,
    /// Pending `PressId`s waiting on `Effect::SendCommand` / HTTP answer.
    open: BTreeSet<PressId>,
    pending_cmd_meta: VecDeque<(Option<PressId>, Option<String>)>,
    /// Serializes queue edit commands in FIFO order (REQ-CON-10, REQ-CON-13).
    edit_in_flight: Option<PressId>,
    moving_to: Option<(PressId, String)>,
    updates: mpsc::UnboundedSender<Update>,
    push: Option<Push>,
    machine_wake_at: Option<Steady>,
    answers: mpsc::UnboundedSender<Answer>,
    wall: GapWatch,
    segno: GapWatch,
}

pub async fn run(
    library: Library,
    account: Account,
    clock: Arc<dyn Clock>,
    seed: u64,
    player: Option<Box<dyn Player>>,
    mut inputs: mpsc::UnboundedReceiver<Input>,
    updates: mpsc::UnboundedSender<Update>,
) {
    let (times_sender, mut times) = mpsc::unbounded_channel();
    let (answers_sender, mut answers) = mpsc::unbounded_channel();
    let http = library.http().clone().with_times(times_sender);
    let policy = if player.is_some() { Policy::desktop() } else { Policy::remote() };
    let device_id = http.install_id();
    let play_store = PlayStore::open(&account.folder, &account.server_id, &account.user_id);
    let mut machine = CoreMachine::new(device_id.clone(), policy, uuid::Uuid::new_v4().into_bytes());
    machine.plays.restore_outbox(play_store.load());

    let mut driver = Driver {
        http,
        library,
        settings: Kept::open(account.folder.join("settings.json")),
        save_at: None,
        colours: Colours::default(),
        ratings: Ratings::default(),
        songs: QueueSongs::default(),
        queues: Queues::default(),
        adding: Adding::default(),
        play_store,
        device_id,
        policy,
        restarts: 0,
        player,
        engine: EngineTrack::default(),
        online: false,
        versions: Versions::default(),
        server_reads: 0,
        sleeper: None,
        pause_in_flight: 0,
        clock: clock.clone(),
        link: Link::new(seed),
        machine,
        live_view: None,
        last_event_id: None,
        open: BTreeSet::new(),
        pending_cmd_meta: VecDeque::new(),
        edit_in_flight: None,
        moving_to: None,
        updates,
        push: None,
        machine_wake_at: None,
        answers: answers_sender,
        wall: GapWatch::default(),
        segno: GapWatch::default(),
    };

    let Settings { volume: level, muted } = driver.settings.value;
    driver.sound(Command::Volume { level, muted });
    driver.publish(Update::Volume { level, muted });
    driver.wall.observe(driver.clock.steady(), driver.clock.wall_ms());
    driver.handle_link(link::Event::Connect);

    loop {
        let now = driver.clock.steady();
        let wake = driver.next_wake(now);
        let wait = wake.map(|time| Duration::from_millis(time.since(now)));
        let save_at = driver.save_at;
        let queues_at = driver.queues.due().filter(|_| driver.online);
        let queues_in = queues_at.map(|time| Duration::from_millis(time.since(now)));
        tokio::select! {
            input = inputs.recv() => match input {
                Some(Input::Connect) => driver.handle_link(link::Event::Connect),
                Some(Input::Woke) => {
                    driver.handle_link(link::Event::Woke);
                    driver.handle_core(CoreEvent::NetworkUp);
                }
                Some(Input::Press(id, press)) => driver.handle_press(id, press),
                Some(Input::Player(event)) => driver.handle_player(event),
                Some(Input::Volume { level, muted }) => driver.volume(level, muted),
                Some(Input::Showing(showing)) => {
                    let step = driver.colours.showing(showing);
                    driver.colour(step);
                }
                Some(Input::Rate { album_id, rating, was }) => {
                    let step = driver.ratings.press(&album_id, rating, was);
                    driver.rating(album_id, &step);
                }
                Some(Input::Unauthorized) => driver.unauthorized(),
                Some(Input::Sleep(done)) => {
                    driver.begin_let_go(Some(done));
                }
                Some(Input::Quit(done)) => {
                    driver.quit(&mut answers).await;
                    let _ = done.send(());
                    return;
                }
                None => return driver.quit(&mut answers).await,
            },
            incoming = next(&mut driver.push) => driver.incoming(incoming),
            Some(time) = times.recv() => { driver.segno_time(time); }
            Some(answer) = answers.recv() => driver.answer(answer),
            () = time::sleep(wait.unwrap_or_default()), if wait.is_some() => driver.timer(),
            () = time::sleep_until(save_at.unwrap_or_else(Instant::now)), if save_at.is_some() => driver.save(),
            () = time::sleep(queues_in.unwrap_or_default()), if queues_in.is_some() => driver.read_queues(),
        }
    }
}

async fn next(push: &mut Option<Push>) -> Incoming {
    match push {
        Some(push) => push.incoming.recv().await.unwrap_or(Incoming::BROKEN),
        None => std::future::pending().await,
    }
}

impl Driver {
    fn core_now(&self) -> CoreNow {
        CoreNow { steady: self.clock.steady().to_core(), wall_ms: self.clock.wall_ms() }
    }

    fn next_wake(&self, now: Steady) -> Option<Steady> {
        match (self.link.next_time(now), self.machine_wake_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn check_late_timer(&mut self) {
        let now = self.clock.steady();
        let late = self.next_wake(now).is_some_and(|due| now.since(due) >= LATE_MS);
        if late {
            self.machine_wake_at = None;
            self.slept();
        }
    }

    fn slept(&mut self) {
        tracing::info!("this computer stood still for a while");
        self.handle_core(CoreEvent::Slept);
        self.handle_link(link::Event::Woke);
    }

    fn handle_link(&mut self, event: link::Event) {
        let now = self.clock.steady();
        for effect in self.link.handle(now, event) {
            match effect {
                link::Effect::Open => {
                    self.push = Some(Push::open(self.http.clone(), self.last_event_id.clone()));
                }
                link::Effect::Drop => {
                    self.push = None;
                    self.handle_core(CoreEvent::WsDisconnected { explicit_quit: false });
                }
                link::Effect::PollQueues => {
                    self.fetch_live();
                }
                link::Effect::PollPage => {
                    self.library.waveforms().ask_again();
                    self.publish(Update::ReadPageAgain);
                }
                link::Effect::Show(connection) => {
                    tracing::info!(?connection, "connection");
                    self.online = connection == Connection::Online;
                    if connection == Connection::SignedOut {
                        self.library.waveforms().signed_out();
                    }
                    if self.online {
                        self.songs.connected();
                        self.queues.connected(now);
                    }
                    self.publish(Update::Connection(connection));
                }
            }
        }
    }

    fn handle_core(&mut self, event: CoreEvent) {
        let now = self.core_now();
        let result = catch_unwind(AssertUnwindSafe(|| self.machine.handle(now, event)));
        match result {
            Ok(effects) => self.run_core_effects(effects),
            Err(_) => self.recover_from_panic(),
        }
    }

    fn press_core(&mut self, cmd: LiveCommand, press_id: Option<PressId>, disliked_album: Option<String>) {
        let now = self.core_now();
        let result = catch_unwind(AssertUnwindSafe(|| self.machine.press(now, cmd)));
        match result {
            Ok(effects) => {
                let sent_command = effects.iter().any(|e| matches!(e, CoreEffect::SendCommand(_)));
                if sent_command {
                    self.pending_cmd_meta.push_back((press_id, disliked_album));
                }
                self.run_core_effects(effects);
                if !sent_command && let Some(id) = press_id {
                    self.finish_press(id, Outcome::Done);
                }
            }
            Err(_) => {
                if let Some(id) = press_id {
                    self.finish_press(id, Outcome::GivenUp);
                }
                self.recover_from_panic();
            }
        }
    }

    fn run_core_effects(&mut self, effects: Vec<CoreEffect>) {
        for effect in effects {
            match effect {
                CoreEffect::OpenWs => {
                    // `Link` owns WebSocket connection lifecycle, retry backoff, and jitter.
                }
                CoreEffect::CloseWs { code } => {
                    if let Some(push) = self.push.take() {
                        tokio::spawn(async move {
                            let _ = time::timeout(CLOSE_TIMEOUT, push.close(code)).await;
                        });
                    }
                }
                CoreEffect::FetchLive => self.fetch_live(),
                CoreEffect::FetchQueue { queue_id, .. } => {
                    self.ask(async move |http| {
                        let path = format!("queues/{}", crate::http::segment(&queue_id));
                        let result = http.get::<CoreQueue>(&path).await.map(Box::new);
                        Some(Answer::Queue { queue_id, result })
                    });
                }
                CoreEffect::SendCommand(cmd) => {
                    let (press_id, disliked_album) =
                        self.pending_cmd_meta.pop_front().unwrap_or((None, None));
                    tracing::info!(?press_id, ?cmd, "send live command");
                    self.ask(async move |http| {
                        let result = http.post::<CommandResponse>("live/command", &cmd).await;
                        Some(Answer::Command { press_id, disliked_album, result })
                    });
                }
                CoreEffect::SendPlayback(patch) => {
                    self.ask(async move |http| {
                        let result = http.patch::<PlaybackAck>("live/playback", &patch).await;
                        Some(Answer::Playback(result))
                    });
                }
                CoreEffect::UploadPlays { upload_id, plays } => {
                    self.ask(async move |http| {
                        #[derive(Deserialize)]
                        struct PlaysAnswer {
                            #[serde(default)]
                            accepted: Vec<String>,
                        }
                        let body = serde_json::json!({ "plays": plays });
                        let result =
                            http.post::<PlaysAnswer>("plays", &body).await.map(|answer| answer.accepted);
                        Some(Answer::PlaysUploaded { upload_id, result })
                    });
                }
                CoreEffect::PersistOutbox(plays) => {
                    self.play_store.save(plays);
                }
                CoreEffect::FetchColours { .. } | CoreEffect::AccentChanged(_) => {
                    // Window accent colours are managed by `self.colours` to preserve `Showing::Loading`
                    // and `Cover.generated` semantics across desktop UIs.
                }
                CoreEffect::Engine(cmd) => self.apply_engine_command(cmd),
                CoreEffect::LiveChanged(live) => self.on_live_changed(&live),
                CoreEffect::WakeAt(steady) => {
                    self.machine_wake_at = Some(Steady::from_core(steady));
                }
                CoreEffect::SignedOut => {
                    self.handle_link(link::Event::Unauthorized);
                }
            }
        }
        self.check_let_go_done();
    }

    fn recover_from_panic(&mut self) {
        self.restarts += 1;
        tracing::error!(restarts = self.restarts, "the machine failed and starts again");
        self.engine.clear();
        self.sound(Command::Stop);
        self.push = None;
        self.pending_cmd_meta.clear();
        self.edit_in_flight = None;
        self.moving_to = None;
        self.machine =
            CoreMachine::new(self.device_id.clone(), self.policy, uuid::Uuid::new_v4().into_bytes());
        self.machine.plays.restore_outbox(self.play_store.load());
        self.publish(Update::Notice(Notice::Internal));
        for id in std::mem::take(&mut self.open) {
            self.publish(Update::Pressed { id, outcome: Outcome::GivenUp });
        }
        if self.restarts > MOST_RESTARTS {
            self.publish(Update::Connection(Connection::Unreachable(Why::ServerError)));
            return;
        }
        self.handle_link(link::Event::Connect);
    }

    fn fetch_live(&self) {
        self.ask(async move |http| {
            let result = http.get::<CoreLive>("live").await.map(Box::new);
            Some(Answer::Live(result))
        });
    }

    fn on_live_changed(&mut self, core_live: &CoreLive) {
        let cached = core_live.queue.as_ref().and_then(|q| self.machine.entries_for(&q.id));
        let mut view = LiveView::from_core(core_live, cached);
        // If the live queue changed, drop queued adds that targeted the previous queue's positions.
        if let Some(queue) = &view.queue {
            for dropped in self.adding.queue_changed(&queue.id) {
                self.finish_press(dropped, Outcome::GivenUp);
            }
        }
        // Apply optimistic pending album rating onto `now`.
        if let Some(now) = view.queue.as_mut().and_then(|q| q.now.as_mut())
            && let Some(album_id) = now.album_id.as_deref()
            && let Some(rating) = self.ratings.pending(album_id)
        {
            now.album_rating = rating;
        }
        let view = Arc::new(view);
        self.live_view = Some((view.clone(), self.clock.steady()));
        self.publish_live();
        self.follow(&view);
        self.sync_next_preload();
    }

    fn publish_live(&self) {
        let Some((view, arrived)) = &self.live_view else {
            return;
        };
        let place = view.queue.as_ref().map(|queue| Anchor {
            position_ms: queue.position_ms_at,
            at: *arrived,
            running: queue.state == QueueState::Playing,
            duration_ms: queue.now.as_ref().map_or(0, |now| now.duration_ms),
        });
        let here = self.here_state(view);
        let facts = self.facts_for(view, here.as_ref());
        self.publish(Update::Live { view: view.clone(), place, here, facts });
    }

    fn here_state(&self, view: &LiveView) -> Option<Here> {
        let PlaybackMode::OnlineActive(active) = &self.machine.mode else {
            return None;
        };
        let index = view.queue.as_ref().filter(|q| q.id == active.queue_id).and_then(|q| {
            q.entries
                .get(active.playback.index)
                .filter(|e| e.entry_id == active.playback.entry_id)
                .map(|_| active.playback.index)
                .or_else(|| q.entries.iter().position(|e| e.entry_id == active.playback.entry_id))
        });
        let duration_ms = self
            .songs
            .get(&active.playback.song_id)
            .map(|s| s.duration_ms)
            .or_else(|| {
                self.machine
                    .entries_for(&active.queue_id)
                    .and_then(|es| es.iter().find(|e| e.entry_id == active.playback.entry_id))
                    .and_then(|e| e.duration_ms)
            })
            .or_else(|| {
                view.queue
                    .as_ref()
                    .and_then(|q| q.now.as_ref())
                    .filter(|n| n.song_id == active.playback.song_id)
                    .map(|n| n.duration_ms)
            })
            .unwrap_or(0);
        Some(Here {
            index,
            song_id: active.playback.song_id.clone(),
            place: Anchor {
                position_ms: self.engine.pos_ms,
                at: self.engine.pos_at,
                running: self.engine.sounding,
                duration_ms,
            },
            playing: true,
            gain: self.engine.current.as_ref().map(|(_, _, g)| *g),
        })
    }

    fn facts_for(&self, view: &LiveView, here: Option<&Here>) -> Facts {
        let moving_to = self.moving_to.as_ref().map(|(_, id)| id.clone());
        let Some(queue) = view.queue.as_ref().filter(|q| !q.items.is_empty()) else {
            return Facts { moving_to, ..Facts::default() };
        };
        let goes = here.is_some() || !queue.finished;
        let index = here.and_then(|h| h.index).unwrap_or(queue.current_index);
        let follows = index + 1 < queue.items.len() || queue.station.is_some() || queue.repeat == Repeat::All;
        Facts { can_go_next: goes && follows, can_go_back: goes, moving_to, lost: None }
    }

    fn handle_press(&mut self, id: PressId, press: Press) {
        self.check_late_timer();
        self.open.insert(id);
        tracing::info!(id = id.0, ?press, "press");

        // Starting a new queue/album/station cancels any pending queued additions.
        if matches!(press, Press::Load { .. } | Press::New | Press::Switch { .. }) {
            for dropped in self.adding.clear() {
                self.finish_press(dropped, Outcome::GivenUp);
            }
        }

        if let Press::PauseHere = press {
            self.engine.fade_next_stop = true;
            self.handle_core(CoreEvent::PauseHere);
            self.finish_press(id, Outcome::Done);
            return;
        }

        // Queue edits are serialized in FIFO order (REQ-CON-10, REQ-CON-13), resolving albums/discs/playlists first.
        if let Press::Edit(edit) = press {
            let seen = self
                .live_view
                .as_ref()
                .and_then(|(v, _)| v.queue.as_ref())
                .map(QueueList::of)
                .unwrap_or_default();
            self.adding.add(id, edit, seen);
            self.pump_adding();
            return;
        }

        self.dispatch_press(id, press);
    }

    fn pump_adding(&mut self) {
        for (read, of) in self.adding.reads() {
            let library = self.library.clone();
            self.ask(async move |_| {
                Some(match library.song_ids(&of).await {
                    Ok(ids) => Answer::SongsRead { read, ids: Ok(ids) },
                    Err(error) if error.code() == Some(&Code::Unauthorized) => Answer::Unauthorized,
                    Err(error) => {
                        Answer::SongsRead { read, ids: Err(library::ReadError::from(error).into()) }
                    }
                })
            });
        }
        while self.edit_in_flight.is_none()
            && let Some((id, next)) = self.adding.next()
        {
            match next {
                Ok((edit, seen)) => {
                    let relocated = if edit.has_place() {
                        let current = self
                            .live_view
                            .as_ref()
                            .and_then(|(v, _)| v.queue.as_ref())
                            .map(QueueList::of)
                            .unwrap_or_default();
                        if seen.items == current.items && seen.is_of(&current.queue_id) {
                            Some(edit)
                        } else {
                            seen.again(&edit, &current)
                        }
                    } else {
                        Some(edit)
                    };
                    match relocated {
                        Some(edit) => {
                            self.edit_in_flight = Some(id);
                            self.dispatch_press(id, Press::Edit(edit));
                        }
                        None => {
                            self.publish(Update::Notice(Notice::QueueChanged));
                            self.finish_press(id, Outcome::Failed);
                        }
                    }
                }
                Err(why) => {
                    self.publish(Update::Notice(Notice::NotAdded(why)));
                    self.finish_press(id, Outcome::Failed);
                }
            }
        }
    }

    fn dispatch_press(&mut self, id: PressId, press: Press) {
        let queue = self.live_view.as_ref().and_then(|(v, _)| v.queue.as_ref());
        let disliked_album = match &press {
            Press::Dislike { album_id } => {
                album_id.clone().or_else(|| queue.and_then(|q| q.now.as_ref()?.album_id.clone()))
            }
            _ => None,
        };
        if matches!(press, Press::Pause) {
            self.engine.fade_next_stop = true;
        }
        if matches!(
            press,
            Press::Play | Press::PlayHere | Press::Load { .. } | Press::Switch { .. } | Press::Jump { .. }
        ) {
            self.engine.local_start_press = true;
        }
        if let Press::Transfer { device_id } = &press {
            self.moving_to = Some((id, device_id.clone()));
            self.publish_live();
        }

        match commands::to_live_command(&press, queue) {
            Ok(Some(cmd)) => self.press_core(cmd, Some(id), disliked_album),
            Ok(None) => self.finish_press(id, Outcome::Done),
            Err(notice) => {
                self.publish(Update::Notice(notice));
                self.finish_press(id, Outcome::Failed);
            }
        }
    }

    fn finish_press(&mut self, id: PressId, outcome: Outcome) {
        let was_edit = self.edit_in_flight == Some(id);
        if was_edit {
            self.edit_in_flight = None;
        }
        if self.moving_to.as_ref().is_some_and(|(mid, _)| *mid == id) {
            self.moving_to = None;
            self.publish_live();
        }
        if self.open.remove(&id) {
            self.publish(Update::Pressed { id, outcome });
        }
        if was_edit {
            self.pump_adding();
        }
    }

    fn handle_player(&mut self, event: player::Event) {
        self.check_late_timer();
        let now = self.clock.steady();
        match event {
            player::Event::Sounding(start) => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    self.engine.sounding = true;
                    self.engine.pos_at = now;
                    self.engine.consecutive_unplayable = 0;
                    self.publish_live();
                }
            }
            player::Event::Place { start, ms } => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    self.engine.pos_ms = ms;
                    self.engine.pos_at = now;
                    self.engine.sounding = true;
                    self.handle_core(CoreEvent::EnginePosition(ms));
                }
            }
            player::Event::Waiting(start) => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    self.engine.sounding = false;
                    self.engine.pos_at = now;
                    self.publish_live();
                }
            }
            player::Event::NextIs(_) => {}
            player::Event::Advanced { from, to } => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == from)
                    && let Some((pre_start, _, next_song_id, next_gain)) = self.engine.preloaded.take()
                    && pre_start == to
                {
                    self.engine.current = Some((to, next_song_id.clone(), next_gain));
                    self.engine.just_advanced_to = Some(next_song_id);
                    self.engine.pos_ms = 0;
                    self.engine.pos_at = now;
                    self.engine.sounding = true;
                    self.engine.consecutive_unplayable = 0;
                    self.handle_core(CoreEvent::EngineTrackEnded);
                    // Clear stale flag in case `EngineTrackEnded` did not emit `PlayNow`.
                    self.engine.just_advanced_to = None;
                }
            }
            player::Event::Ended(start) => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    self.engine.clear();
                    self.handle_core(CoreEvent::EngineTrackEnded);
                }
            }
            player::Event::Failed { start, reason, .. } => {
                let Some((_, song_id, _)) = self.engine.current.take_if(|(s, _, _)| *s == start) else {
                    return;
                };
                self.engine.preloaded = None;
                self.engine.sounding = false;
                if reason == Reason::Unplayable {
                    self.engine.consecutive_unplayable += 1;
                    let can_skip = self.engine.consecutive_unplayable < MAX_CONSECUTIVE_UNPLAYABLE
                        && self.next_entry_for_active().is_some();
                    if can_skip {
                        let title = self.songs.get(&song_id).map(|s| s.title.clone()).unwrap_or_default();
                        self.publish(Update::Notice(Notice::Skipped { title }));
                        self.press_core(LiveCommand::Next, None, None);
                    } else {
                        self.publish(Update::Notice(Notice::PlaybackFailed(Reason::Unplayable)));
                        self.handle_core(CoreEvent::PauseHere);
                    }
                } else {
                    self.publish(Update::Notice(Notice::PlaybackFailed(reason)));
                    self.handle_core(CoreEvent::PauseHere);
                }
            }
            player::Event::Busy(start) => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    self.engine.clear();
                    self.publish(Update::Notice(Notice::DidNotStart));
                    self.handle_core(CoreEvent::PauseHere);
                }
            }
        }
    }

    fn apply_engine_command(&mut self, cmd: EngineCommand) {
        let now = self.clock.steady();
        match cmd {
            EngineCommand::PlayNow { song_id, position_ms } => {
                // If mpv already gaplessly advanced to this exact track at 0 ms, keep playing seamlessly!
                if position_ms == 0
                    && self.engine.just_advanced_to.take().as_deref() == Some(song_id.as_str())
                {
                    self.sync_next_preload();
                    self.publish_live();
                    return;
                }
                self.engine.just_advanced_to = None;
                let was_playing = self.engine.current.is_some();
                let gain = self.gain_for_active(&song_id);
                let start = self.engine.alloc_start();
                let current_item = self.make_item(start, &song_id, gain);
                let next_entry = self.next_entry_for_active();
                let next_item = next_entry.map(|(entry_id, next_song_id, next_gain)| {
                    let next_start = self.engine.alloc_start();
                    self.engine.preloaded = Some((next_start, entry_id, next_song_id.clone(), next_gain));
                    self.make_item(next_start, &next_song_id, next_gain)
                });
                if next_item.is_none() {
                    self.engine.preloaded = None;
                }
                let why = self.start_why(was_playing);
                self.engine.local_start_press = false;
                self.engine.fade_next_stop = false;
                let fades_in = position_ms > 0 && !was_playing;
                self.engine.current = Some((start, song_id, gain));
                self.engine.pos_ms = position_ms;
                self.engine.pos_at = now;
                self.engine.sounding = false;
                self.sound(Command::Load {
                    current: current_item,
                    next: next_item,
                    at_ms: position_ms,
                    fades_in,
                    why,
                });
                self.publish_live();
            }
            EngineCommand::Seek { position_ms } => {
                self.engine.pos_ms = position_ms;
                self.engine.pos_at = now;
                self.sound(Command::Seek { ms: position_ms });
                self.publish_live();
            }
            EngineCommand::Stop => {
                let fade = std::mem::take(&mut self.engine.fade_next_stop);
                self.engine.clear();
                self.sound(if fade { Command::FadeOut } else { Command::Stop });
                self.publish_live();
            }
        }
    }

    fn start_why(&self, was_playing: bool) -> player::Why {
        if self.engine.local_start_press {
            return player::Why::Pressed;
        }
        if let Some(ap) = self.machine.current_live().and_then(|l| l.active_player.as_ref())
            && ap.activation_kind == ActivationKind::Transfer
        {
            return player::Why::PlayOn { from: None };
        }
        if was_playing { player::Why::GoesOn } else { player::Why::Asked { from: None } }
    }

    fn make_item(&self, start: StartId, song_id: &str, gain: Gain) -> Item {
        let suffix = self.songs.get(song_id).and_then(|s| s.file.suffix.clone());
        Item {
            start,
            gain_db: gain.db,
            media: Arc::new(SongMedia {
                http: self.http.clone(),
                song_id: song_id.to_owned(),
                suffix,
                runtime: tokio::runtime::Handle::current(),
            }),
        }
    }

    fn gain_for_active(&self, song_id: &str) -> Gain {
        if let PlaybackMode::OnlineActive(active) = &self.machine.mode
            && let Some(entries) = self.machine.entries_for(&active.queue_id)
            && let Some(idx) = entries.iter().position(|e| e.entry_id == active.playback.entry_id)
        {
            return list::gain_for(entries, idx, self.songs.known());
        }
        list::gain_for_song(self.songs.get(song_id))
    }

    fn next_entry_for_active(&self) -> Option<(String, String, Gain)> {
        let PlaybackMode::OnlineActive(active) = &self.machine.mode else {
            return None;
        };
        let entries = self.machine.entries_for(&active.queue_id)?;
        let cur = entries.iter().position(|e| e.entry_id == active.playback.entry_id)?;
        let next_idx = match active.repeat {
            RepeatMode::One => cur,
            RepeatMode::All if !entries.is_empty() => (cur + 1) % entries.len(),
            _ if cur + 1 < entries.len() => cur + 1,
            _ => return None,
        };
        let next: &QueueEntry = entries.get(next_idx)?;
        let gain = list::gain_for(entries, next_idx, self.songs.known());
        Some((next.entry_id.clone(), next.song_id.clone(), gain))
    }

    /// Keeps mpv's gapless next item aligned with the live queue and repeat mode.
    fn sync_next_preload(&mut self) {
        if self.engine.current.is_none() {
            return;
        }
        let wanted = self.next_entry_for_active();
        let already_matches = match (&self.engine.preloaded, &wanted) {
            (Some((_, cur_eid, cur_sid, cur_gain)), Some((want_eid, want_sid, want_gain))) => {
                cur_eid == want_eid && cur_sid == want_sid && (cur_gain.db - want_gain.db).abs() < 0.01
            }
            (None, None) => true,
            _ => false,
        };
        if already_matches {
            return;
        }
        match wanted {
            Some((entry_id, song_id, gain)) => {
                let start = self.engine.alloc_start();
                let item = self.make_item(start, &song_id, gain);
                self.engine.preloaded = Some((start, entry_id, song_id, gain));
                self.sound(Command::SetNext(Some(item)));
            }
            None => {
                self.engine.preloaded = None;
                self.sound(Command::SetNext(None));
            }
        }
    }

    fn follow(&mut self, view: &LiveView) {
        let queue = view.queue.as_ref();
        let step = self.colours.playing(queue.and_then(|queue| queue.now.as_ref()?.cover.clone()));
        self.colour(step);
        let Some((queue, read)) = queue.and_then(|queue| Some((queue, self.songs.needs(queue)?))) else {
            return;
        };
        let path = match &read {
            Read::Queue => format!("queues/{}?include=songs", crate::http::segment(&queue.id)),
            Read::Songs(ids) => {
                let encoded: Vec<_> = ids.iter().map(|id| crate::http::segment(id)).collect();
                format!("songs?ids={}", encoded.join(","))
            }
        };
        self.ask(async move |http| {
            let answer = match read {
                Read::Queue => http.get(&path).await.map(songs::Answer::Queue),
                Read::Songs(asked) => match http.get::<Songs>(&path).await {
                    Err(Error::Refused { code: Code::NotFound, .. }) => Ok(songs::Answer::TooOld),
                    answer => answer.map(|answer| songs::Answer::Songs { asked, songs: answer.items }),
                },
            };
            Some(
                answer.map_or_else(
                    |error| otherwise(&error, Answer::Songs(songs::Answer::None)),
                    Answer::Songs,
                ),
            )
        });
    }

    fn read_queues(&mut self) {
        let Some(mut etag) = self.queues.read(self.clock.steady()) else { return };
        self.ask(async move |http| {
            Some(match library::queues(&http, &mut etag).await {
                Ok(changed) => Answer::Queues { changed, etag },
                Err(error) => otherwise(&error, Answer::NoQueues),
            })
        });
    }

    fn colour(&self, step: colour::Step) {
        if let Some(colour) = step.show {
            self.publish(Update::Colour(colour));
        }
        if let Some(cover_id) = step.ask {
            self.ask(async move |http| {
                let path = format!("covers/{}/accent", crate::http::segment(&cover_id));
                let palette = match http.get::<Palette>(&path).await {
                    Ok(palette) => Ok(Some(palette)),
                    Err(
                        Error::Refused { code: Code::Unavailable, .. } | Error::NoAnswer(_) | Error::NotSegno,
                    ) => Err(()),
                    Err(Error::Refused { code: Code::Unauthorized, .. }) => {
                        return Some(Answer::Unauthorized);
                    }
                    Err(_) => Ok(None),
                };
                Some(Answer::Palette { cover_id, palette })
            });
        }
    }

    fn rating(&self, album_id: String, step: &ratings::Step) {
        if let Some(rating) = step.show {
            self.publish(Update::Rated { album_id: album_id.clone(), rating });
        }
        if step.failed {
            self.publish(Update::Notice(Notice::NotRated));
        }
        if let Some(rating) = step.send {
            #[derive(Deserialize)]
            struct Rating {
                rating: u8,
            }
            self.ask(async move |http| {
                let body = serde_json::json!({ "rating": rating });
                let path = format!("albums/{}/rating", crate::http::segment(&album_id));
                let answer = http.put::<Rating>(&path, &body).await;
                Some(match answer {
                    Ok(Rating { rating }) => Answer::Rated { album_id, rating: Some(rating) },
                    Err(error) => otherwise(&error, Answer::Rated { album_id, rating: None }),
                })
            });
        }
    }

    fn volume(&mut self, level: f64, muted: bool) {
        self.sound(Command::Volume { level, muted });
        self.settings.value = Settings { volume: level, muted };
        self.publish(Update::Volume { level, muted });
        self.save_at.get_or_insert_with(|| Instant::now() + SAVE_AFTER);
    }

    fn save(&mut self) {
        if self.save_at.take().is_some() {
            self.settings.save();
        }
    }

    fn ask<F: Future<Output = Option<Answer>> + Send + 'static>(&self, ask: impl FnOnce(Http) -> F) {
        let (question, answers) = (ask(self.http.clone()), self.answers.clone());
        tokio::spawn(async move {
            if let Some(answer) = question.await {
                let _ = answers.send(answer);
            }
        });
    }

    fn sound(&self, command: Command) {
        if let Some(player) = &self.player {
            player.send(command);
        }
    }

    fn publish(&self, update: Update) {
        let _ = self.updates.send(update);
    }

    fn unauthorized(&mut self) {
        self.push = None;
        self.handle_core(CoreEvent::SignOut);
        self.handle_link(link::Event::Unauthorized);
    }

    fn incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Heard => self.handle_link(link::Event::Heard),
            Incoming::Frame { envelope, hello_device_id, hello_heartbeat_ms, server_ms, news } => {
                if server_ms > 0 && self.segno_time(server_ms) {
                    return;
                }
                if !envelope.id.is_empty() {
                    self.last_event_id = Some(envelope.id.clone());
                }
                let is_hello = matches!(envelope.frame, segno_core::api::PushFrame::Hello { .. });
                if is_hello {
                    // Align `Machine`'s device ID with the server-assigned device ID (multi-account support).
                    if let Some(id) = hello_device_id
                        && id != self.device_id
                    {
                        self.device_id = id.clone();
                        let saved = self.machine.plays.outbox().to_vec();
                        self.machine = CoreMachine::new(id, self.policy, uuid::Uuid::new_v4().into_bytes());
                        self.machine.plays.restore_outbox(saved);
                    }
                    let heartbeat_ms = hello_heartbeat_ms.unwrap_or(25_000);
                    self.handle_link(link::Event::Hello { heartbeat_ms });
                    self.read_server();
                    self.handle_core(CoreEvent::WsConnected);
                } else {
                    self.handle_link(link::Event::Heard);
                }

                if let Some(news) = news {
                    self.handle_news(news);
                }
                self.handle_core(CoreEvent::WsFrame(envelope));
            }
            Incoming::Server(server) => {
                self.server_reads += 1;
                self.answer(Answer::Server(self.server_reads, server));
            }
            Incoming::Unauthorized => self.unauthorized(),
            Incoming::Closed { code, why } => {
                self.push = None;
                self.handle_link(link::Event::Closed { code, why });
                self.handle_core(CoreEvent::WsDisconnected { explicit_quit: false });
            }
        }
    }

    fn handle_news(&mut self, news: News) {
        match news {
            News::Library { generation } => {
                self.library.waveforms().library_changed(generation.as_deref());
                self.library_changed();
            }
            News::Waveforms(song_ids) => self.library.waveforms().ready(&song_ids),
            News::Queues => self.queues.changed(self.clock.steady()),
            News::Resume { album_id, point } => {
                self.library.resume_moved(&album_id, point.as_deref());
                self.library_changed();
            }
            News::All => {
                self.library.missed_events();
                self.library.waveforms().missed_events();
                self.library_changed();
                self.queues.changed(self.clock.steady());
            }
            News::Rated { album_id, rating } => {
                if let Some(rating) = self.ratings.news(&album_id, rating) {
                    self.publish(Update::Rated { album_id, rating });
                }
            }
        }
    }

    fn read_server(&mut self) {
        self.server_reads += 1;
        let (read, library) = (self.server_reads, self.library.clone());
        self.ask(async move |_| Some(Answer::Server(read, library.server().await.ok()?)));
    }

    fn library_changed(&mut self) {
        self.publish(Update::ReadPageAgain);
        self.songs.changed();
        if let Some((view, _)) = self.live_view.clone() {
            self.follow(&view);
        }
    }

    fn answer(&mut self, answer: Answer) {
        match answer {
            Answer::Live(result) => {
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::LiveFetched(mapped));
            }
            Answer::Queue { queue_id, result } => {
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::QueueFetched { queue_id, result: mapped });
            }
            Answer::Command { press_id, disliked_album, result } => {
                if press_id.is_none() && self.pause_in_flight > 0 {
                    self.pause_in_flight -= 1;
                }
                match result {
                    Ok(resp) => {
                        self.handle_core(CoreEvent::CommandAnswered(Ok(resp)));
                        if let Some(album_id) = disliked_album {
                            self.publish(Update::Notice(Notice::Disliked { album_id }));
                        }
                        if let Some(id) = press_id {
                            self.finish_press(id, Outcome::Done);
                        }
                    }
                    Err(err) => {
                        let api_err = err.to_api_error();
                        self.handle_core(CoreEvent::CommandAnswered(Err(api_err)));
                        if let Some(id) = press_id {
                            let notice = match err {
                                Error::Refused { code: Code::Unauthorized, .. } => None,
                                Error::Refused {
                                    code: Code::VersionConflict | Code::IndexMismatch, ..
                                } => Some(Notice::QueueChanged),
                                Error::Refused { code, .. } => Some(Notice::Refused(code)),
                                Error::NoAnswer(_) | Error::NotSegno | Error::Unexpected(_) => {
                                    Some(Notice::SegnoDidNotAnswer)
                                }
                            };
                            if let Some(notice) = notice {
                                self.publish(Update::Notice(notice));
                            }
                            self.finish_press(id, Outcome::Failed);
                        }
                    }
                }
                self.check_let_go_done();
            }
            Answer::Playback(result) => {
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::PlaybackAnswered(mapped));
            }
            Answer::PlaysUploaded { upload_id, result } => {
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::PlaysUploaded { upload_id, result: mapped });
            }
            Answer::SongsRead { read, ids } => {
                self.adding.answer(read, &ids);
                self.pump_adding();
            }
            Answer::Songs(answer) => {
                let is_over = matches!(answer, songs::Answer::None);
                if let Some((songs, missing)) = self.songs.read(answer) {
                    self.publish(Update::Songs { songs, missing });
                    self.sync_next_preload();
                }
                if !is_over && let Some((view, _)) = self.live_view.clone() {
                    self.follow(&view);
                }
            }
            Answer::Queues { changed, etag } => {
                self.queues.answered(etag);
                if let Some(queues) = changed {
                    self.publish(Update::Queues(queues));
                }
            }
            Answer::NoQueues => self.queues.failed(self.clock.steady()),
            Answer::Server(read, _) if read != self.server_reads => {}
            Answer::Server(_, server) => {
                let versions = server.versions();
                if versions != self.versions {
                    tracing::info!(?versions, "versions");
                    self.versions = versions;
                    self.publish(Update::Versions(versions));
                }
                if let Some(palette) = server.fallback() {
                    let step = self.colours.fallback(palette);
                    self.colour(step);
                }
            }
            Answer::Palette { cover_id, palette } => {
                let step = self.colours.answer(&cover_id, palette);
                self.colour(step);
            }
            Answer::Rated { album_id, rating } => {
                let step = self.ratings.answer(&album_id, rating);
                self.rating(album_id, &step);
            }
            Answer::Unauthorized => self.unauthorized(),
        }
    }

    fn timer(&mut self) {
        let now = self.clock.steady();
        let Some(due) = self.next_wake(now).filter(|due| *due <= now) else {
            return;
        };
        let wall = self.clock.wall_ms();
        let gap = self.wall.observe(now, wall) || now.since(due) >= LATE_MS;
        if gap {
            self.machine_wake_at = None;
            self.slept();
            return;
        }
        if self.link.next_time(now).is_some_and(|t| t <= now) {
            self.handle_link(link::Event::Time);
        }
        if self.machine_wake_at.is_some_and(|t| t <= now) {
            self.machine_wake_at = None;
            self.handle_core(CoreEvent::Time);
        }
    }

    fn segno_time(&mut self, time_ms: u64) -> bool {
        let gap = self.segno.observe(self.clock.steady(), time_ms);
        if gap {
            self.slept();
        }
        gap
    }

    fn begin_let_go(&mut self, done: Option<blocking::Sender<()>>) {
        if let Some(done) = done {
            self.sleeper = Some(done);
        }
        if matches!(self.machine.mode, PlaybackMode::OnlineActive(_)) {
            self.engine.fade_next_stop = true;
            self.pause_in_flight += 1;
            self.press_core(LiveCommand::Pause, None, None);
        }
        self.check_let_go_done();
    }

    fn has_let_go(&self) -> bool {
        !matches!(self.machine.mode, PlaybackMode::OnlineActive(_)) && self.pause_in_flight == 0
    }

    fn check_let_go_done(&mut self) {
        if self.has_let_go()
            && let Some(sleeper) = self.sleeper.take()
        {
            let _ = sleeper.send(());
        }
    }

    async fn quit(&mut self, answers: &mut mpsc::UnboundedReceiver<Answer>) {
        self.save();
        self.begin_let_go(None);
        let ratings_until = Instant::now() + RATINGS_TIMEOUT;
        let settle = async {
            loop {
                let rates = self.ratings.on_their_way() && Instant::now() < ratings_until;
                if self.has_let_go() && !rates {
                    break;
                }
                let now = self.clock.steady();
                let wait = self.next_wake(now).map(|t| Duration::from_millis(t.since(now)));
                tokio::select! {
                    Some(answer) = answers.recv() => self.answer(answer),
                    () = time::sleep(wait.unwrap_or(LET_GO_TIMEOUT)) => self.timer(),
                    () = time::sleep_until(ratings_until), if rates => {}
                }
            }
        };
        if time::timeout(LET_GO_TIMEOUT, settle).await.is_err() {
            tracing::warn!("quit: Segno did not take the last place");
        }
        if self.ratings.on_their_way() {
            tracing::warn!("quit: Segno did not answer a rating");
        }
        for id in std::mem::take(&mut self.open) {
            self.publish(Update::Pressed { id, outcome: Outcome::GivenUp });
        }
        if let Some(push) = self.push.take() {
            let _ = time::timeout(CLOSE_TIMEOUT, push.quit()).await;
        }
        self.sound(Command::Stop);
        self.player = None;
    }
}

fn otherwise(error: &Error, answer: Answer) -> Answer {
    if error.code() == Some(&Code::Unauthorized) { Answer::Unauthorized } else { answer }
}
