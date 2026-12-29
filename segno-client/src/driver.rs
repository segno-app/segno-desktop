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
        ActivationKind, CommandResponse, Live as CoreLive, LiveCommand, PlaybackAck, PlaybackPatch,
        Queue as CoreQueue, QueueEntry, RepeatMode,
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
        edit::Edit,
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
/// Bounded wait for song metadata (ReplayGain + suffix) before starting an uncached first track (REQ-SND-03).
const METADATA_WAIT_MS: u64 = 1_500;
const SAVE_AFTER: Duration = Duration::from_secs(1);
/// After that the mistake comes back with every try.
const MOST_RESTARTS: u32 = 3;
/// Stop auto-skipping after this many consecutive unplayable tracks.
const MAX_CONSECUTIVE_UNPLAYABLE: usize = 5;
/// Maximum outstanding `SetNext` preloads remembered for mpv `Advanced`/`NextIs` reconciliation.
const MAX_PRELOAD_HISTORY: usize = 16;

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

/// Metadata carried alongside one queued `POST /live/command` call.
struct PendingCommand {
    cmd: LiveCommand,
    press_id: Option<PressId>,
    disliked_album: Option<String>,
    is_local_start: bool,
    is_pause: bool,
    is_create_queue: bool,
    retry_move: Option<RetryMove>,
}

/// Context needed to retry an `Edit::Move` once after `409 version_conflict` (REQ-CON-10).
#[derive(Clone)]
struct RetryMove {
    edit: Edit,
    seen: QueueList,
    captured: Option<Vec<String>>,
}

/// Deferred `Command::Load` waiting briefly for `QueueSongs` so ReplayGain is accurate on track 1 (REQ-SND-03).
struct PendingLoad {
    song_id: String,
    position_ms: u64,
    was_playing: bool,
    why: player::Why,
    was_local_start: bool,
    deadline: Steady,
}

/// What an async HTTP request brought back.
enum Answer {
    Live(Result<Box<CoreLive>, Error>),
    Queue {
        queue_id: String,
        result: Result<Box<CoreQueue>, Error>,
    },
    Command {
        generation: u64,
        press_id: Option<PressId>,
        disliked_album: Option<String>,
        is_pause: bool,
        is_create_queue: bool,
        retry_move: Option<RetryMove>,
        result: Result<CommandResponse, Error>,
    },
    Playback {
        generation: u64,
        result: Result<PlaybackAck, Error>,
    },
    PlaysUploaded {
        upload_id: u64,
        result: Result<Vec<String>, Error>,
    },
    SongsRead {
        generation: u64,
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
    current_was_local_start: bool,
    /// FIFO history of recently sent `SetNext` items so mpv `Advanced(from, old_next)` reconciles cleanly.
    pending_preloads: VecDeque<(StartId, String /* entry_id */, String /* song_id */, Gain)>,
    /// Most recent `NextIs` preload acknowledged by mpv; never evicted while still armed (I2).
    confirmed_next: Option<StartId>,
    /// Set when mpv gaplessly advanced to `song_id` before `segno-core` emitted `PlayNow`.
    just_advanced_to: Option<String>,
    pos_ms: u64,
    pos_at: Steady,
    sounding: bool,
    consecutive_unplayable: usize,
    fade_next_stop: Option<bool>,
    local_start_intent: bool,
}

impl EngineTrack {
    fn alloc_start(&mut self) -> StartId {
        self.next_start_id += 1;
        StartId(self.next_start_id)
    }

    fn record_preload(&mut self, start: StartId, entry_id: String, song_id: String, gain: Gain) {
        self.pending_preloads.push_back((start, entry_id, song_id, gain));
        while self.pending_preloads.len() > MAX_PRELOAD_HISTORY {
            if let Some(pos) =
                self.pending_preloads.iter().position(|(s, _, _, _)| Some(*s) != self.confirmed_next)
            {
                self.pending_preloads.remove(pos);
            } else {
                break;
            }
        }
    }

    fn latest_preload(&self) -> Option<&(StartId, String, String, Gain)> {
        self.pending_preloads.back()
    }

    fn ack_preload(&mut self, ack: Option<StartId>) {
        self.confirmed_next = ack;
        if let Some(id) = ack
            && let Some(pos) = self.pending_preloads.iter().position(|(s, _, _, _)| *s == id)
        {
            self.pending_preloads.drain(..pos);
        }
    }

    fn take_preload(&mut self, target: StartId) -> Option<(StartId, String, String, Gain)> {
        let pos = self.pending_preloads.iter().position(|(s, _, _, _)| *s == target)?;
        self.pending_preloads.drain(..pos);
        self.confirmed_next = None;
        self.pending_preloads.pop_front()
    }

    fn clear(&mut self) {
        self.current = None;
        self.current_was_local_start = false;
        self.pending_preloads.clear();
        self.confirmed_next = None;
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
    /// Bumped on sleep/sign-out/panic recovery so stale in-flight HTTP answers are discarded.
    generation: u64,
    player: Option<Box<dyn Player>>,
    engine: EngineTrack,
    pending_load: Option<PendingLoad>,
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
    /// Queue summary key `(id, items_version, finished, current_index)` for Earlier Queues invalidation (I6).
    last_queue_summary: Option<(String, u64, bool, usize)>,
    last_event_id: Option<String>,
    /// Pending `PressId`s awaiting an outcome (`Update::Pressed`).
    open: BTreeSet<PressId>,
    /// Pending command metadata attached to the next `CoreEffect::SendCommand`.
    staged_cmd_meta: VecDeque<StagedMeta>,
    /// Strict FIFO command serialization (I8).
    cmd_in_flight: bool,
    cmd_queue: VecDeque<PendingCommand>,
    /// Latest-wins serialized playback patch queue (I8).
    patch_in_flight: bool,
    pending_patch: Option<PlaybackPatch>,
    /// Serializes queue edit commands in FIFO order (REQ-CON-10, REQ-CON-13).
    edit_in_flight: Option<PressId>,
    /// Waiting for an initial `NewQueue` before draining the first edit on a new account (I4).
    creating_queue: bool,
    /// Waiting for fresh `GET /live` before retrying a conflicted `Edit::Move` once (I11).
    conflict_retry: Option<(PressId, RetryMove)>,
    moving_to: Option<(PressId, String)>,
    updates: mpsc::UnboundedSender<Update>,
    push: Option<Push>,
    machine_wake_at: Option<Steady>,
    answers: mpsc::UnboundedSender<Answer>,
    wall: GapWatch,
    segno: GapWatch,
}

#[derive(Default)]
struct StagedMeta {
    press_id: Option<PressId>,
    disliked_album: Option<String>,
    is_local_start: bool,
    is_pause: bool,
    is_create_queue: bool,
    retry_move: Option<RetryMove>,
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
        generation: 0,
        player,
        engine: EngineTrack::default(),
        pending_load: None,
        online: false,
        versions: Versions::default(),
        server_reads: 0,
        sleeper: None,
        pause_in_flight: 0,
        clock: clock.clone(),
        link: Link::new(seed),
        machine,
        live_view: None,
        last_queue_summary: None,
        last_event_id: None,
        open: BTreeSet::new(),
        staged_cmd_meta: VecDeque::new(),
        cmd_in_flight: false,
        cmd_queue: VecDeque::new(),
        patch_in_flight: false,
        pending_patch: None,
        edit_in_flight: None,
        creating_queue: false,
        conflict_retry: None,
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
                    driver.begin_let_go(Some(done), false);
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
        let mut wake: Option<Steady> = None;
        for candidate in
            [self.link.next_time(now), self.machine_wake_at, self.pending_load.as_ref().map(|p| p.deadline)]
                .into_iter()
                .flatten()
        {
            wake = Some(wake.map_or(candidate, |cur| cur.min(candidate)));
        }
        wake
    }

    fn check_late_timer(&mut self) {
        let now = self.clock.steady();
        let late = self.next_wake(now).is_some_and(|due| now.since(due) >= LATE_MS);
        if late {
            self.machine_wake_at = None;
            self.slept();
        }
    }

    /// Cancels all waiting edits, queued commands, and open presses as `GivenUp`, invalidating stale HTTP answers.
    fn cancel_pending_presses(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        for dropped in self.adding.clear() {
            self.finish_press(dropped, Outcome::GivenUp);
        }
        self.staged_cmd_meta.clear();
        self.cmd_queue.clear();
        self.cmd_in_flight = false;
        self.patch_in_flight = false;
        self.pending_patch = None;
        self.edit_in_flight = None;
        self.creating_queue = false;
        self.conflict_retry = None;
        self.moving_to = None;
        self.pause_in_flight = 0;
        self.engine.local_start_intent = false;
        self.pending_load = None;
        for id in std::mem::take(&mut self.open) {
            self.publish(Update::Pressed { id, outcome: Outcome::GivenUp });
        }
    }

    fn slept(&mut self) {
        tracing::info!("this computer stood still for a while");
        self.engine.fade_next_stop = Some(false);
        self.cancel_pending_presses();
        self.handle_core(CoreEvent::Slept);
        self.handle_link(link::Event::Woke);
    }

    fn handle_link(&mut self, event: link::Event) {
        let now = self.clock.steady();
        let effects = self.link.handle(now, event);
        self.run_link_effects(now, effects);
    }

    fn run_link_effects(&mut self, now: Steady, effects: Vec<link::Effect>) {
        for effect in effects {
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

    fn press_core(&mut self, cmd: LiveCommand, meta: StagedMeta) {
        let press_id = meta.press_id;
        let now = self.core_now();
        let result = catch_unwind(AssertUnwindSafe(|| self.machine.press(now, cmd)));
        match result {
            Ok(effects) => {
                let sent_command = effects.iter().any(|e| matches!(e, CoreEffect::SendCommand(_)));
                if sent_command {
                    self.staged_cmd_meta.push_back(meta);
                } else {
                    if meta.is_local_start {
                        self.engine.local_start_intent = false;
                    }
                    if meta.is_pause && self.pause_in_flight > 0 {
                        self.pause_in_flight -= 1;
                    }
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
        // Note whether a `LiveChanged` in this same batch indicates a pause (for smooth FadeOut vs instant Stop).
        let live_paused = effects.iter().any(|e| {
            matches!(
                e,
                CoreEffect::LiveChanged(live)
                    if live.active_player.is_none()
                        && live.queue.as_ref().is_some_and(|q| q.state == segno_core::api::QueueState::Paused)
            )
        });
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
                    let meta = self.staged_cmd_meta.pop_front().unwrap_or_default();
                    self.cmd_queue.push_back(PendingCommand {
                        cmd,
                        press_id: meta.press_id,
                        disliked_album: meta.disliked_album,
                        is_local_start: meta.is_local_start,
                        is_pause: meta.is_pause,
                        is_create_queue: meta.is_create_queue,
                        retry_move: meta.retry_move,
                    });
                    self.drain_commands();
                }
                CoreEffect::SendPlayback(patch) => {
                    self.pending_patch = Some(patch);
                    self.drain_patch();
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
                CoreEffect::Engine(cmd) => self.apply_engine_command(cmd, live_paused),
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

    fn drain_commands(&mut self) {
        // I8: Never overtake an in-flight PATCH /live/playback (e.g., Pause overtaking Seek).
        if self.cmd_in_flight || self.patch_in_flight {
            return;
        }
        let Some(next) = self.cmd_queue.pop_front() else {
            return;
        };
        self.cmd_in_flight = true;
        if next.is_local_start {
            self.engine.local_start_intent = true;
        }
        let generation = self.generation;
        let PendingCommand { cmd, press_id, disliked_album, is_pause, is_create_queue, retry_move, .. } =
            next;
        tracing::info!(?press_id, ?cmd, "send live command");
        self.ask(async move |http| {
            let result = http.post::<CommandResponse>("live/command", &cmd).await;
            Some(Answer::Command {
                generation,
                press_id,
                disliked_album,
                is_pause,
                is_create_queue,
                retry_move,
                result,
            })
        });
    }

    fn drain_patch(&mut self) {
        if self.patch_in_flight || self.cmd_in_flight {
            return;
        }
        let Some(patch) = self.pending_patch.take() else {
            return;
        };
        self.patch_in_flight = true;
        let generation = self.generation;
        self.ask(async move |http| {
            let result = http.patch::<PlaybackAck>("live/playback", &patch).await;
            Some(Answer::Playback { generation, result })
        });
    }

    fn recover_from_panic(&mut self) {
        self.restarts += 1;
        tracing::error!(restarts = self.restarts, "the machine failed and starts again");
        self.engine.clear();
        self.sound(Command::Stop);
        self.push = None;
        self.cancel_pending_presses();
        self.machine =
            CoreMachine::new(self.device_id.clone(), self.policy, uuid::Uuid::new_v4().into_bytes());
        self.machine.plays.restore_outbox(self.play_store.load());
        self.publish(Update::Notice(Notice::Internal));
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
        let now = self.clock.steady();
        let cached = core_live.queue.as_ref().and_then(|q| self.machine.entries_for(&q.id));
        let mut view = LiveView::from_core(core_live, cached);
        // If the live queue changed, drop queued adds that targeted the previous queue's positions.
        if let Some(queue) = &view.queue {
            for dropped in self.adding.queue_changed(&queue.id) {
                self.finish_press(dropped, Outcome::GivenUp);
            }
        }
        // Invalidate Earlier Queues cache when the live queue's identity, items, finished state, or track changes (I6).
        let summary_key =
            view.queue.as_ref().map(|q| (q.id.clone(), q.items_version, q.finished, q.current_index));
        if summary_key != self.last_queue_summary {
            let had_prev = self.last_queue_summary.is_some();
            self.last_queue_summary = summary_key;
            if had_prev && self.online {
                self.queues.changed(now);
            }
        }
        // Apply optimistic pending album rating onto `now`.
        if let Some(now_block) = view.queue.as_mut().and_then(|q| q.now.as_mut())
            && let Some(album_id) = now_block.album_id.as_deref()
            && let Some(rating) = self.ratings.pending(album_id)
        {
            now_block.album_rating = rating;
        }
        let view = Arc::new(view);
        self.live_view = Some((view.clone(), now));
        self.publish_live();
        self.follow(&view);
        self.sync_next_preload();
        // If a conflicted Edit::Move was waiting for a fresh live view, retry it once now (I11).
        if let Some((id, retry)) = self.conflict_retry.take() {
            self.retry_conflicted_move(id, retry);
        }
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
            // REQ-SND-09: headphone disconnect stops immediately without fading out.
            self.engine.fade_next_stop = Some(false);
            self.handle_core(CoreEvent::PauseHere);
            self.finish_press(id, Outcome::Done);
            return;
        }

        // Queue edits are serialized in FIFO order (REQ-CON-10, REQ-CON-13), capturing exact entryIds at press time (I11).
        if let Press::Edit(edit) = press {
            let queue = self.live_view.as_ref().and_then(|(v, _)| v.queue.as_ref());
            let seen = queue.map(QueueList::of).unwrap_or_default();
            let captured = commands::capture_entry_ids(&edit, queue);
            self.adding.add(id, edit, seen, captured);
            self.pump_adding();
            return;
        }

        self.dispatch_press(id, press);
    }

    fn pump_adding(&mut self) {
        let generation = self.generation;
        for (read, of) in self.adding.reads() {
            let library = self.library.clone();
            self.ask(async move |_| {
                Some(match library.song_ids(&of).await {
                    Ok(ids) => Answer::SongsRead { generation, read, ids: Ok(ids) },
                    Err(error) if error.code() == Some(&Code::Unauthorized) => Answer::Unauthorized,
                    Err(error) => Answer::SongsRead {
                        generation,
                        read,
                        ids: Err(library::ReadError::from(error).into()),
                    },
                })
            });
        }
        // I4: On a new account with no live queue yet, create one before sending the first addition.
        if self.edit_in_flight.is_none()
            && !self.creating_queue
            && self.adding.has_ready()
            && self.live_view.as_ref().and_then(|(v, _)| v.queue.as_ref()).is_none()
        {
            self.creating_queue = true;
            let cmd = LiveCommand::NewQueue {
                name: None,
                song_ids: None,
                index: None,
                position_ms: None,
                target_here: false,
                target: None,
            };
            self.press_core(cmd, StagedMeta { is_create_queue: true, ..StagedMeta::default() });
            return;
        }
        while self.edit_in_flight.is_none()
            && !self.creating_queue
            && let Some((id, next)) = self.adding.next()
        {
            match next {
                Ok((edit, seen, captured)) => {
                    self.dispatch_edit(id, edit, seen, captured, true);
                }
                Err(why) => {
                    self.publish(Update::Notice(Notice::NotAdded(why)));
                    self.finish_press(id, Outcome::Failed);
                }
            }
        }
    }

    fn dispatch_edit(
        &mut self,
        id: PressId,
        edit: Edit,
        seen: QueueList,
        captured: Option<Vec<String>>,
        allow_conflict_retry: bool,
    ) {
        let queue = self.live_view.as_ref().and_then(|(v, _)| v.queue.as_ref());
        let relocated = if edit.has_place() && captured.is_none() {
            let current = queue.map(QueueList::of).unwrap_or_default();
            if seen.items == current.items && seen.is_of(&current.queue_id) {
                Some(edit.clone())
            } else {
                seen.again(&edit, &current)
            }
        } else if let Edit::Move { .. } = &edit {
            // Recompute target gap `to` if the queue changed while waiting, while keeping captured entryIds.
            // If the surrounding rows vanished, fail with QueueChanged rather than moving between unrelated rows (I11).
            let current = queue.map(QueueList::of).unwrap_or_default();
            if seen.items == current.items && seen.is_of(&current.queue_id) {
                Some(edit.clone())
            } else {
                seen.again(&edit, &current)
            }
        } else {
            Some(edit.clone())
        };
        let Some(relocated) = relocated else {
            self.publish(Update::Notice(Notice::QueueChanged));
            self.finish_press(id, Outcome::Failed);
            self.pump_adding();
            return;
        };
        match commands::edit_command(&relocated, queue, captured.as_deref()) {
            Ok(cmd) => {
                self.edit_in_flight = Some(id);
                let retry_move = (allow_conflict_retry && matches!(edit, Edit::Move { .. }))
                    .then_some(RetryMove { edit, seen, captured });
                self.press_core(cmd, StagedMeta { press_id: Some(id), retry_move, ..StagedMeta::default() });
            }
            Err(notice) => {
                self.publish(Update::Notice(notice));
                self.finish_press(id, Outcome::Failed);
                self.pump_adding();
            }
        }
    }

    fn retry_conflicted_move(&mut self, id: PressId, retry: RetryMove) {
        if !self.open.contains(&id) {
            return;
        }
        self.dispatch_edit(id, retry.edit, retry.seen, retry.captured, false);
    }

    fn dispatch_press(&mut self, id: PressId, press: Press) {
        let view = self.live_view.as_ref().map(|(v, _)| v.as_ref());
        let queue = view.and_then(|v| v.queue.as_ref());
        let disliked_album = match &press {
            Press::Dislike { album_id } => {
                album_id.clone().or_else(|| queue.and_then(|q| q.now.as_ref()?.album_id.clone()))
            }
            _ => None,
        };
        let is_pause = matches!(press, Press::Pause);
        if is_pause {
            // REQ-SND-08: explicit pause fades smoothly.
            self.engine.fade_next_stop = Some(true);
        }
        let is_local_start = matches!(
            press,
            Press::Play | Press::PlayHere | Press::Load { .. } | Press::Switch { .. } | Press::Jump { .. }
        );
        // I1: Explicit user playback action in the app clears prior headphone inhibition without altering remote routing.
        if is_local_start {
            self.machine.output_inhibited = false;
        }
        if let Press::Transfer { device_id } = &press {
            if device_id == &self.device_id {
                self.machine.output_inhibited = false;
            }
            self.moving_to = Some((id, device_id.clone()));
            self.publish_live();
        }

        let can_play = self.player.is_some();
        match commands::to_live_command(&press, view, can_play, &self.device_id) {
            Ok(Some(cmd)) => self.press_core(
                cmd,
                StagedMeta {
                    press_id: Some(id),
                    disliked_album,
                    is_local_start,
                    is_pause,
                    ..StagedMeta::default()
                },
            ),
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
                    let was_waiting = !self.engine.sounding;
                    let expected = Anchor {
                        position_ms: self.engine.pos_ms,
                        at: self.engine.pos_at,
                        running: self.engine.sounding,
                        duration_ms: 0,
                    }
                    .position(now);
                    self.engine.pos_ms = ms;
                    self.engine.pos_at = now;
                    self.engine.sounding = true;
                    self.handle_core(CoreEvent::EnginePosition(ms));
                    // I9: Republish running anchor when recovering from buffering or on noticeable drift.
                    if was_waiting || expected.abs_diff(ms) >= 1_000 {
                        self.publish_live();
                    }
                }
            }
            player::Event::Waiting(start) => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    self.engine.sounding = false;
                    self.engine.pos_at = now;
                    self.publish_live();
                }
            }
            player::Event::NextIs(ack) => {
                self.engine.ack_preload(ack);
            }
            player::Event::Advanced { from, to } => {
                // I2: Match `to` across recent preloads so a raced `SetNext` never desynchronizes mpv & core.
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == from)
                    && let Some((_, _, next_song_id, next_gain)) = self.engine.take_preload(to)
                {
                    self.engine.current = Some((to, next_song_id.clone(), next_gain));
                    self.engine.current_was_local_start = false;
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
                self.engine.pending_preloads.clear();
                self.engine.sounding = false;
                if reason == Reason::Unplayable {
                    self.engine.consecutive_unplayable += 1;
                    // I10: Use explicit Next semantics so Repeat One on a corrupt song does not loop forever.
                    let can_skip = self.engine.consecutive_unplayable < MAX_CONSECUTIVE_UNPLAYABLE
                        && self.next_skip_entry().is_some();
                    if can_skip {
                        let title = self.songs.get(&song_id).map(|s| s.title.clone()).unwrap_or_default();
                        self.publish(Update::Notice(Notice::Skipped { title }));
                        self.press_core(LiveCommand::Next, StagedMeta::default());
                    } else {
                        self.publish(Update::Notice(Notice::PlaybackFailed(Reason::Unplayable)));
                        self.release_playback_without_inhibiting();
                    }
                } else {
                    self.publish(Update::Notice(Notice::PlaybackFailed(reason)));
                    self.release_playback_without_inhibiting();
                }
            }
            player::Event::Busy(start) => {
                if self.engine.current.as_ref().is_some_and(|(s, _, _)| *s == start) {
                    let was_local = self.engine.current_was_local_start;
                    self.engine.clear();
                    // REQ-PLY-16 / FB-PLY-04: silent refusal on remote starts when player is busy.
                    if was_local {
                        self.publish(Update::Notice(Notice::DidNotStart));
                    }
                    self.release_playback_without_inhibiting();
                }
            }
        }
    }

    /// Stops playback and releases active player on the server WITHOUT setting headphone `output_inhibited` (I1).
    fn release_playback_without_inhibiting(&mut self) {
        self.pending_load = None;
        self.engine.fade_next_stop = Some(false);
        self.press_core(LiveCommand::Pause, StagedMeta { is_pause: true, ..StagedMeta::default() });
    }

    fn apply_engine_command(&mut self, cmd: EngineCommand, live_paused: bool) {
        let now = self.clock.steady();
        match cmd {
            EngineCommand::PlayNow { song_id, position_ms, .. } => {
                // If mpv already gaplessly advanced to this exact track at 0 ms, keep playing seamlessly!
                if position_ms == 0
                    && self.engine.just_advanced_to.take().as_deref() == Some(song_id.as_str())
                {
                    self.pending_load = None;
                    self.sync_next_preload();
                    self.publish_live();
                    return;
                }
                self.engine.just_advanced_to = None;
                // I3: Cancel any earlier deferred load so a superseded track never loads over this one.
                self.pending_load = None;
                let was_playing = self.engine.current.is_some();
                let was_local_start = std::mem::take(&mut self.engine.local_start_intent);
                let why = self.start_why(was_playing, was_local_start);
                self.engine.fade_next_stop = None;

                // I3: If song metadata (ReplayGain + suffix) is not yet fetched for an uncached queue,
                // start fetching immediately and hold `Command::Load` briefly (up to METADATA_WAIT_MS).
                if self.songs.get(&song_id).is_none() && self.ensure_queue_songs_fetching() {
                    self.pending_load = Some(PendingLoad {
                        song_id,
                        position_ms,
                        was_playing,
                        why,
                        was_local_start,
                        deadline: Steady(now.0.saturating_add(METADATA_WAIT_MS)),
                    });
                    return;
                }
                self.issue_load(song_id, position_ms, was_playing, why, was_local_start);
            }
            EngineCommand::Seek { position_ms } => {
                if let Some(pending) = &mut self.pending_load {
                    pending.position_ms = position_ms;
                    return;
                }
                self.engine.pos_ms = position_ms;
                self.engine.pos_at = now;
                self.sound(Command::Seek { ms: position_ms });
                self.publish_live();
            }
            EngineCommand::Stop => {
                self.pending_load = None;
                self.engine.local_start_intent = false;
                // M1: Use smooth FadeOut for explicit/remote pauses (REQ-SND-08); instant Stop for headphone/sleep/takeover (REQ-SND-09).
                let fade = self.engine.fade_next_stop.take().unwrap_or(live_paused);
                self.engine.clear();
                self.sound(if fade { Command::FadeOut } else { Command::Stop });
                self.publish_live();
            }
        }
    }

    fn issue_load(
        &mut self,
        song_id: String,
        position_ms: u64,
        was_playing: bool,
        why: player::Why,
        was_local_start: bool,
    ) {
        let now = self.clock.steady();
        let gain = self.gain_for_active(&song_id);
        let start = self.engine.alloc_start();
        let current_item = self.make_item(start, &song_id, gain);
        self.engine.pending_preloads.clear();
        self.engine.confirmed_next = None;
        let next_entry = self.next_preload_entry();
        let next_item = next_entry.map(|(entry_id, next_song_id, next_gain)| {
            let next_start = self.engine.alloc_start();
            self.engine.record_preload(next_start, entry_id, next_song_id.clone(), next_gain);
            // Initial Load arms `next` immediately in mpv without a separate `NextIs` event (I2).
            self.engine.confirmed_next = Some(next_start);
            self.make_item(next_start, &next_song_id, next_gain)
        });
        let fades_in = position_ms > 0 && !was_playing;
        self.engine.current = Some((start, song_id, gain));
        self.engine.current_was_local_start = was_local_start;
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

    fn flush_pending_load(&mut self) {
        if let Some(pending) = self.pending_load.take() {
            self.issue_load(
                pending.song_id,
                pending.position_ms,
                pending.was_playing,
                pending.why,
                pending.was_local_start,
            );
        }
    }

    /// Ensures `QueueSongs` has kicked off a fetch for the current active queue if not already reading.
    fn ensure_queue_songs_fetching(&mut self) -> bool {
        if let Some(core_live) = self.machine.current_live()
            && let Some(core_q) = core_live.queue.as_ref()
        {
            let cached = self.machine.entries_for(&core_q.id);
            let queue = crate::api::Queue::from_core(core_q, cached);
            if !queue.items.is_empty() {
                if let Some(read) = self.songs.needs(&queue) {
                    self.start_songs_read(&queue.id, read);
                }
                return true;
            }
        }
        false
    }

    fn start_why(&self, was_playing: bool, was_local_start: bool) -> player::Why {
        if was_local_start {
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

    /// Automatic gapless successor (Repeat One repeats the current entry).
    fn next_preload_entry(&self) -> Option<(String, String, Gain)> {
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

    /// Explicit Next successor for unplayable-track skipping (never returns the same failing entry under Repeat One, I10).
    fn next_skip_entry(&self) -> Option<(String, String)> {
        let PlaybackMode::OnlineActive(active) = &self.machine.mode else {
            return None;
        };
        let entries = self.machine.entries_for(&active.queue_id)?;
        let cur = entries.iter().position(|e| e.entry_id == active.playback.entry_id)?;
        let next_idx = if cur + 1 < entries.len() {
            cur + 1
        } else if active.repeat == RepeatMode::All && entries.len() > 1 {
            0
        } else {
            return None;
        };
        let next = entries.get(next_idx)?;
        (next.entry_id != active.playback.entry_id).then(|| (next.entry_id.clone(), next.song_id.clone()))
    }

    /// Keeps mpv's gapless next item aligned with the live queue and repeat mode.
    fn sync_next_preload(&mut self) {
        if self.engine.current.is_none() {
            return;
        }
        let wanted = self.next_preload_entry();
        let already_matches = match (self.engine.latest_preload(), &wanted) {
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
                self.engine.record_preload(start, entry_id, song_id, gain);
                self.sound(Command::SetNext(Some(item)));
            }
            None => {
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
        self.start_songs_read(&queue.id, read);
    }

    fn start_songs_read(&self, queue_id: &str, read: Read) {
        let path = match &read {
            Read::Queue => format!("queues/{}?include=songs", crate::http::segment(queue_id)),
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
        self.cancel_pending_presses();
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
                // If a conflicted move was waiting on a live fetch that failed, fail it cleanly and resume additions (I11).
                if self.conflict_retry.is_some()
                    && let Some((id, _)) = self.conflict_retry.take()
                {
                    self.publish(Update::Notice(Notice::QueueChanged));
                    self.finish_press(id, Outcome::Failed);
                    self.pump_adding();
                }
            }
            Answer::Queue { queue_id, result } => {
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::QueueFetched { queue_id, result: mapped });
            }
            Answer::Command {
                generation,
                press_id,
                disliked_album,
                is_pause,
                is_create_queue,
                retry_move,
                result,
            } => {
                if generation != self.generation {
                    return;
                }
                self.cmd_in_flight = false;
                if is_pause && self.pause_in_flight > 0 {
                    self.pause_in_flight -= 1;
                }
                if is_create_queue {
                    self.creating_queue = false;
                }
                match result {
                    Ok(resp) => {
                        self.handle_core(CoreEvent::CommandAnswered(Ok(resp)));
                        // Clear local_start_intent if command did not result in local playback (M2).
                        if !matches!(self.machine.mode, PlaybackMode::OnlineActive(_)) {
                            self.engine.local_start_intent = false;
                        }
                        if let Some(album_id) = disliked_album {
                            self.publish(Update::Notice(Notice::Disliked { album_id }));
                        }
                        if let Some(id) = press_id {
                            self.finish_press(id, Outcome::Done);
                        }
                        if is_create_queue {
                            self.pump_adding();
                        }
                    }
                    Err(err) => {
                        self.engine.local_start_intent = false;
                        let api_err = err.to_api_error();
                        self.handle_core(CoreEvent::CommandAnswered(Err(api_err)));
                        // I4: If implicit queue creation fails, fail ready queued edits once instead of retrying forever.
                        if is_create_queue {
                            let notice = match err {
                                Error::Refused { code: Code::Unauthorized, .. } => None,
                                Error::Refused { code, .. } => Some(Notice::Refused(code)),
                                Error::NoAnswer(_) | Error::NotSegno | Error::Unexpected(_) => {
                                    Some(Notice::SegnoDidNotAnswer)
                                }
                            };
                            if let Some(notice) = notice {
                                self.publish(Update::Notice(notice));
                            }
                            while let Some((id, _)) = self.adding.next() {
                                self.finish_press(id, Outcome::Failed);
                            }
                        } else if err.code() == Some(&Code::VersionConflict)
                            && let (Some(id), Some(retry)) = (press_id, retry_move)
                        {
                            self.edit_in_flight = None;
                            self.conflict_retry = Some((id, retry));
                            self.fetch_live();
                        } else if let Some(id) = press_id {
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
                if self.pending_patch.is_some() && self.cmd_queue.front().is_some_and(|c| c.is_pause) {
                    self.drain_patch();
                }
                self.drain_commands();
                self.drain_patch();
                self.check_let_go_done();
            }
            Answer::Playback { generation, result } => {
                if generation != self.generation {
                    return;
                }
                self.patch_in_flight = false;
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::PlaybackAnswered(mapped));
                // I8: Flush any coalesced newer Seek PATCH before sending a queued Pause.
                if self.pending_patch.is_some() && self.cmd_queue.front().is_some_and(|c| c.is_pause) {
                    self.drain_patch();
                }
                self.drain_commands();
                self.drain_patch();
            }
            Answer::PlaysUploaded { upload_id, result } => {
                let mapped = result.map_err(|e| e.to_api_error());
                self.handle_core(CoreEvent::PlaysUploaded { upload_id, result: mapped });
            }
            Answer::SongsRead { generation, read, ids } => {
                if generation != self.generation {
                    return;
                }
                self.adding.answer(read, &ids);
                self.pump_adding();
            }
            Answer::Songs(answer) => {
                let is_over = matches!(answer, songs::Answer::None);
                if let Some((songs, missing)) = self.songs.read(answer) {
                    self.publish(Update::Songs { songs, missing });
                    // I3: Flush deferred track-1 load now that ReplayGain metadata has arrived.
                    if self.pending_load.as_ref().is_some_and(|p| self.songs.get(&p.song_id).is_some()) {
                        self.flush_pending_load();
                    }
                    self.sync_next_preload();
                } else if is_over && self.pending_load.is_some() {
                    // Metadata fetch failed; do not hold playback up.
                    self.flush_pending_load();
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
                if versions != Versions::Fit && self.link.is_up() {
                    let now = self.clock.steady();
                    self.handle_core(CoreEvent::WsDisconnected { explicit_quit: true });
                    let effects = self.link.incompatible();
                    self.run_link_effects(now, effects);
                    return;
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
        if self.pending_load.as_ref().is_some_and(|p| p.deadline <= now) {
            self.flush_pending_load();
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

    fn begin_let_go(&mut self, done: Option<blocking::Sender<()>>, fade: bool) {
        if let Some(done) = done {
            self.sleeper = Some(done);
        }
        // I7: Preserve Pause intent if a Pause was already queued/in-flight while core transitioned to Idle.
        let needs_pause = matches!(self.machine.mode, PlaybackMode::OnlineActive(_))
            || self.pause_in_flight > 0
            || self.cmd_queue.iter().any(|c| c.is_pause);
        self.cancel_pending_presses();
        if needs_pause {
            self.engine.fade_next_stop = Some(fade);
            self.pause_in_flight += 1;
            self.press_core(LiveCommand::Pause, StagedMeta { is_pause: true, ..StagedMeta::default() });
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
        self.begin_let_go(None, false);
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
        self.cancel_pending_presses();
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
