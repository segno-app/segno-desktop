//! Runs the machine: brings it the events of clock, network and app, and carries out its effects in order.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, mpsc as blocking},
    time::Duration,
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::mpsc,
    time::{self, Instant},
};

use crate::{
    api::{CommandAnswer, LiveView, Palette, Queue, QueueWithSongs, Songs},
    client::{Account, Update},
    clock::{Clock, GapWatch},
    colour::{self, Colours, Showing},
    commands,
    files::Kept,
    http::{Code, Error, Http},
    library::{self, EarlierQueue, Library, Server, Versions},
    machine::{
        Effect, Event, Frame, Machine, News, ReadId, Steady,
        holder::{CallId, Cue, ReadFailure, Sound, WriteFailure},
        lane::{AddFailure, Failure, Notice, Press, QueueList},
        link::{Connection, Why},
        plays::{UnseenPlay, Verdict},
    },
    media::SongMedia,
    outbox::{Outbox, Play},
    player::{self, Command, Item, Player},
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

pub enum Input {
    Connect,
    Woke,
    Press(Press),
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
    #[cfg(test)]
    Mistake,
}

/// What a request brought.
enum Answer {
    Command {
        id: String,
        answer: Result<CommandAnswer, Failure>,
    },
    /// Of a poll (§11.3).
    Changed {
        etag: Option<String>,
        asked_after: u64,
        view: Box<LiveView>,
    },
    QueueRead {
        call: CallId,
        answer: Result<Box<QueueWithSongs>, ReadFailure>,
    },
    Written {
        call: CallId,
        answer: Result<Box<Queue>, WriteFailure>,
    },
    Lease(Option<Box<LiveView>>),
    SongsRead {
        read: ReadId,
        ids: Result<Vec<String>, AddFailure>,
    },
    Songs(songs::Answer),
    Queues {
        /// `None` when they are as before.
        changed: Option<Arc<[EarlierQueue]>>,
        etag: Option<String>,
    },
    NoQueues,
    /// To the read with this number.
    Server(u64, Server),
    Palette {
        cover_id: String,
        palette: Result<Option<Palette>, ()>,
    },
    Rated {
        album_id: String,
        rating: Option<u8>,
    },
    /// The plays with these ids were sent.
    Uploaded(Vec<String>, Upload),
    Unauthorized,
}

enum Upload {
    Taken,
    Rejected,
    NoAnswer,
}

/// What the core remembers between two runs.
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

struct Driver {
    http: Http,
    library: Library,
    settings: Kept<Settings>,
    /// The settings changed and are saved then. A moved volume slider would write in every moment.
    save_at: Option<Instant>,
    colours: Colours,
    ratings: Ratings,
    songs: QueueSongs,
    queues: Queues,
    seed: u64,
    /// How often the machine was started again after a mistake in it.
    restarts: u32,
    player: Option<Box<dyn Player>>,
    outbox: Outbox,
    online: bool,
    versions: Versions,
    /// How often `GET /server` was asked.
    server_reads: u64,
    /// Told when nothing plays here any more and Segno knows it.
    sleeper: Option<blocking::Sender<()>>,
    clock: Arc<dyn Clock>,
    machine: Machine,
    updates: mpsc::UnboundedSender<Update>,
    push: Option<Push>,
    wake_at: Option<Steady>,
    /// Of the queues whose live view was read last.
    etag: Option<String>,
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
    let mut driver = Driver {
        http: library.http().clone().with_times(times_sender),
        library,
        settings: Kept::open(account.folder.join("settings.json")),
        save_at: None,
        colours: Colours::default(),
        ratings: Ratings::default(),
        songs: QueueSongs::default(),
        queues: Queues::default(),
        seed,
        restarts: 0,
        player,
        outbox: Outbox::open(&account.folder, &account.server_id, &account.user_id, wall_time(&*clock, None)),
        online: false,
        versions: Versions::default(),
        server_reads: 0,
        sleeper: None,
        clock: clock.clone(),
        machine: Machine::new(seed),
        updates,
        push: None,
        wake_at: None,
        etag: None,
        answers: answers_sender,
        wall: GapWatch::default(),
        segno: GapWatch::default(),
    };
    let Settings { volume: level, muted } = driver.settings.value;
    driver.sound(Command::Volume { level, muted });
    driver.publish(Update::Volume { level, muted });
    driver.wall.observe(driver.clock.steady(), driver.clock.wall_ms());
    driver.handle(Event::Connect);
    loop {
        let wait = driver.wake_at.map(|time| Duration::from_millis(time.since(driver.clock.steady())));
        let save_at = driver.save_at;
        // Offline, the next connection sends them.
        let upload_at = driver.outbox.again_at().filter(|_| driver.online);
        let upload_in = upload_at.map(|time| Duration::from_millis(time.since(driver.clock.steady())));
        let queues_at = driver.queues.due().filter(|_| driver.online);
        let queues_in = queues_at.map(|time| Duration::from_millis(time.since(driver.clock.steady())));
        tokio::select! {
            input = inputs.recv() => match input {
                Some(Input::Connect) => driver.handle(Event::Connect),
                Some(Input::Woke) => driver.handle(Event::Woke),
                Some(Input::Press(press)) => driver.handle(Event::Press(press)),
                Some(Input::Player(event)) => driver.handle(Event::Player(event)),
                Some(Input::Volume { level, muted }) => driver.volume(level, muted),
                Some(Input::Showing(showing)) => {
                    let step = driver.colours.showing(showing);
                    driver.colour(step);
                }
                Some(Input::Rate { album_id, rating, was }) => {
                    let step = driver.ratings.press(&album_id, rating, was);
                    driver.rating(album_id, &step);
                }
                Some(Input::Unauthorized) => driver.handle(Event::Unauthorized),
                Some(Input::Sleep(done)) => {
                    driver.sleeper = Some(done);
                    driver.handle(Event::LetGo);
                }
                Some(Input::Quit(done)) => {
                    driver.quit(&mut answers).await;
                    let _ = done.send(());
                    return;
                }
                #[cfg(test)]
                Some(Input::Mistake) => driver.handle(Event::Mistake),
                None => return driver.quit(&mut answers).await,
            },
            incoming = next(&mut driver.push) => driver.incoming(incoming),
            Some(time) = times.recv() => { driver.segno_time(time); }
            Some(answer) = answers.recv() => driver.answer(answer),
            () = time::sleep(wait.unwrap_or_default()), if wait.is_some() => driver.timer(),
            () = time::sleep_until(save_at.unwrap_or_else(Instant::now)), if save_at.is_some() => driver.save(),
            () = time::sleep(upload_in.unwrap_or_default()), if upload_in.is_some() => driver.upload(),
            () = time::sleep(queues_in.unwrap_or_default()), if queues_in.is_some() => driver.read_queues(),
        }
    }
}

/// Waits for ever without a push channel.
async fn next(push: &mut Option<Push>) -> Incoming {
    match push {
        // The task always says why it ends, so a silent end is a broken connection too.
        Some(push) => push.incoming.recv().await.unwrap_or(Incoming::BROKEN),
        None => std::future::pending().await,
    }
}

impl Driver {
    fn handle(&mut self, event: Event) {
        // Whatever comes first after a sleep nobody announced, the late timer comes before it.
        let late = self.wake_at.is_some_and(|due| self.clock.steady().since(due) >= LATE_MS);
        if late && !matches!(event, Event::Time | Event::Slept) {
            self.wake_at = None;
            self.handle(Event::Slept);
        }
        let now = self.clock.steady();
        // A mistake in the machine must not end the app silently, nor leave music that nobody can stop (REQ-QLT-03).
        let effects = catch_unwind(AssertUnwindSafe(|| self.machine.handle(now, event)));
        for effect in effects.unwrap_or_else(|_| self.start_again(now)) {
            match effect {
                Effect::OpenPush { since } => self.push = Some(Push::open(self.http.clone(), since)),
                Effect::DropPush => self.push = None,
                Effect::WakeAt(time) => self.wake_at = Some(time),
                Effect::PollLive { asked_after } => {
                    let poll = poll(self.http.clone(), self.etag.clone(), asked_after, self.answers.clone());
                    tokio::spawn(poll);
                }
                Effect::Call { id, press } => {
                    tracing::info!(id, ?press, "press");
                    tokio::spawn(call(self.http.clone(), id, press, self.answers.clone()));
                }
                Effect::Notify(notice) => {
                    tracing::info!(?notice, "notice");
                    self.publish(Update::Notice(notice));
                }
                Effect::ReadPageAgain => self.publish(Update::ReadPageAgain),
                Effect::ShowConnection(connection) => {
                    tracing::info!(?connection, "connection");
                    self.online = connection == Connection::Online;
                    self.upload();
                    if self.online {
                        self.songs.connected();
                        self.queues.connected(now);
                    }
                    self.publish(Update::Connection(connection));
                }
                Effect::ShowLive => {
                    let live = self.machine.live();
                    if let Some(view) = live.shown() {
                        let (mut view, place, here) =
                            (view.clone(), self.machine.place(), self.machine.here());
                        let now = view.queue.as_ref().and_then(|queue| queue.now.as_ref());
                        let pending = now.and_then(|now| self.ratings.pending(now.album_id.as_deref()?));
                        if let Some(rating) = pending
                            && let Some(now) =
                                Arc::make_mut(&mut view).queue.as_mut().and_then(|queue| queue.now.as_mut())
                        {
                            now.album_rating = rating;
                        }
                        self.publish(Update::Live {
                            view: view.clone(),
                            place,
                            here,
                            facts: self.machine.facts(),
                        });
                        self.follow(&view);
                    }
                }
                Effect::ReadQueue { call, queue_id } => {
                    self.ask(async move |http| {
                        Some(match http.get(&format!("queues/{queue_id}?include=songs")).await {
                            Ok(queue) => Answer::QueueRead { call, answer: Ok(queue) },
                            Err(error) => match error.code() {
                                Some(Code::Unauthorized) => Answer::Unauthorized,
                                Some(Code::NotFound) => {
                                    Answer::QueueRead { call, answer: Err(ReadFailure::Gone) }
                                }
                                _ => Answer::QueueRead { call, answer: Err(ReadFailure::NoAnswer) },
                            },
                        })
                    });
                }
                Effect::Write { call, write } => {
                    tracing::info!(?call, body = ?write.body, if_match = write.if_match, command = ?write.command, "write");
                    self.ask(async move |http| {
                        let (body, headers) = commands::playback(&write);
                        let path = format!("queues/{}/playback", write.queue_id);
                        Some(match http.write(&path, &body, &headers).await {
                            Ok(queue) => Answer::Written { call, answer: Ok(queue) },
                            Err(error) if error.code() == Some(&Code::Unauthorized) => Answer::Unauthorized,
                            Err(error) => Answer::Written { call, answer: Err(failure(error)) },
                        })
                    });
                }
                Effect::ReadSongs { read, of } => {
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
                Effect::ReadLease => {
                    self.ask(async move |http| Some(Answer::Lease(http.get("live").await.ok())));
                }
                Effect::Sound(sound) => self.play(sound),
                Effect::Play(verdict) => self.keep(verdict),
            }
        }
        if self.machine.has_let_go()
            && let Some(sleeper) = self.sleeper.take()
        {
            let _ = sleeper.send(());
        }
    }

    /// The machine after a panic, whose place the panic itself has logged. Segno still knows this computer as the
    /// player; the new machine finds that in the first view and gives it back.
    fn start_again(&mut self, now: Steady) -> Vec<Effect> {
        self.restarts += 1;
        tracing::error!(restarts = self.restarts, "the machine failed and starts again");
        self.sound(Command::Stop);
        self.push = None;
        self.outbox.nothing_plays();
        self.machine = Machine::new(self.seed.wrapping_add(self.restarts.into()));
        self.publish(Update::Notice(Notice::Internal));
        if self.restarts > MOST_RESTARTS {
            return vec![Effect::ShowConnection(Connection::Unreachable(Why::ServerError))];
        }
        self.machine.handle(now, Event::Connect)
    }

    /// What the live view means for colour and songs.
    fn follow(&mut self, view: &LiveView) {
        let queue = view.queue.as_ref();
        let step = self.colours.playing(queue.and_then(|queue| queue.now.as_ref()?.cover.clone()));
        self.colour(step);
        let Some((queue, read)) = queue.and_then(|queue| Some((queue, self.songs.needs(queue)?))) else {
            return;
        };
        let path = match &read {
            Read::Queue => format!("queues/{}?include=songs", queue.id),
            Read::Songs(ids) => format!("songs?ids={}", ids.join(",")),
        };
        self.ask(async move |http| {
            let answer = match read {
                Read::Queue => http.get(&path).await.map(songs::Answer::Queue),
                Read::Songs(asked) => match http.get::<Songs>(&path).await {
                    // Ids Segno does not know are only left out (§5.2).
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
                let palette = match http.get::<Palette>(&format!("covers/{cover_id}/accent")).await {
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
                let answer = http.put::<Rating>(&format!("albums/{album_id}/rating"), &body).await;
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

    fn keep(&mut self, verdict: Verdict) {
        tracing::info!(?verdict, "a play without Segno");
        let kept = |play: UnseenPlay| Play {
            play_id: uuid::Uuid::new_v4().to_string(),
            client_played_at: wall_time(&*self.clock, Some(play.ended)),
            started_at: wall_time(&*self.clock, Some(play.started)),
            song_id: play.song_id,
            queue_id: play.queue_id,
            played_ms: play.played_ms,
            unfinished: None,
        };
        match verdict {
            Verdict::Reached(play) => self.outbox.add_unfinished(play.start, kept(play)),
            Verdict::Seen(start) => self.outbox.forget(start),
            Verdict::Unseen(play) => {
                self.outbox.add(play.start, kept(play));
                self.upload();
            }
        }
    }

    fn upload(&mut self) {
        if !self.online {
            return;
        }
        let Some(plays) = self.outbox.send() else { return };
        let now = wall_time(&*self.clock, None);
        self.ask(async move |http| {
            let body = serde_json::json!({ "clientNow": now, "plays": plays });
            let result = match http.post::<serde_json::Value>("plays", &body).await {
                Ok(answer) => {
                    tracing::info!(%answer, "plays uploaded");
                    Upload::Taken
                }
                Err(error) if error.code() == Some(&Code::Unauthorized) => return Some(Answer::Unauthorized),
                Err(error) => {
                    tracing::info!(%error, "plays not uploaded");
                    if is_rejection(&error) { Upload::Rejected } else { Upload::NoAnswer }
                }
            };
            Some(Answer::Uploaded(plays.into_iter().map(|play| play.play_id).collect(), result))
        });
    }

    fn play(&self, sound: Sound) {
        let item = |cue: Cue| Item {
            start: cue.start,
            gain_db: cue.gain.db,
            media: Arc::new(SongMedia {
                http: self.http.clone(),
                song_id: cue.song_id,
                suffix: cue.suffix,
                runtime: tokio::runtime::Handle::current(),
            }),
        };
        self.sound(match sound {
            Sound::Load { current, next, at_ms, fades_in, why } => {
                Command::Load { current: item(current), next: next.map(item), at_ms, fades_in, why }
            }
            Sound::SetNext(next) => Command::SetNext(next.map(item)),
            Sound::Seek { ms } => Command::Seek { ms },
            Sound::Stop => Command::Stop,
            Sound::FadeOut => Command::FadeOut,
        });
    }

    fn sound(&self, command: Command) {
        if let Some(player) = &self.player {
            player.send(command);
        }
    }

    fn publish(&self, update: Update) {
        // An app that no longer listens is about to quit.
        let _ = self.updates.send(update);
    }

    fn incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Heard => self.handle(Event::Heard),
            Incoming::Frame { id, server_ms, frame } => {
                // First of all: nothing may start or go on after a sleep. The new connection brings the frame again.
                if server_ms.is_some_and(|time| self.segno_time(time)) {
                    return;
                }
                match &frame {
                    // Not only when the app shows that it is online again: Segno can be updated in less time.
                    Frame::Hello { .. } => self.read_server(),
                    Frame::News(News::Library) => self.library_changed(),
                    Frame::News(News::Queues) => self.queues.changed(self.clock.steady()),
                    Frame::News(News::Resume { album_id, point }) => {
                        self.library.resume_moved(album_id, point.as_deref());
                        self.library_changed();
                    }
                    Frame::News(News::All) => {
                        self.library.missed_events();
                        self.library_changed();
                        self.queues.changed(self.clock.steady());
                    }
                    Frame::News(News::Rated { album_id, rating }) => {
                        if let Some(rating) = self.ratings.news(album_id, *rating) {
                            self.publish(Update::Rated { album_id: album_id.clone(), rating });
                        }
                    }
                    _ => {}
                }
                self.handle(Event::Frame { id, frame });
            }
            Incoming::Server(server) => {
                self.server_reads += 1;
                self.answer(Answer::Server(self.server_reads, server));
            }
            Incoming::Unauthorized => {
                self.push = None;
                self.handle(Event::Unauthorized);
            }
            Incoming::Closed { code, why } => {
                self.push = None;
                self.handle(Event::Closed { code, why });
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
        if let Some(view) = self.machine.live().shown().cloned() {
            self.follow(&view);
        }
    }

    fn answer(&mut self, answer: Answer) {
        match answer {
            Answer::Command { id, answer } => self.handle(Event::Answer { id, answer }),
            Answer::Changed { etag, asked_after, view } => {
                self.etag = etag;
                self.handle(Event::LiveRead { asked_after, view });
            }
            Answer::QueueRead { call, answer } => self.handle(Event::QueueRead { call, answer }),
            Answer::Written { call, answer } => {
                let answer_is =
                    answer.as_ref().map(|queue| (queue.version, queue.current_index, queue.state));
                tracing::info!(?call, ?answer_is, "written");
                self.handle(Event::Written { call, answer });
            }
            Answer::Uploaded(ids, Upload::Taken) => {
                self.outbox.done(&ids);
                self.upload();
            }
            Answer::Uploaded(ids, Upload::Rejected) => self.outbox.rejected(self.clock.steady(), &ids),
            Answer::Uploaded(_, Upload::NoAnswer) => self.outbox.failed(self.clock.steady()),
            Answer::Songs(answer) => {
                let is_over = matches!(answer, songs::Answer::None);
                if let Some((songs, missing)) = self.songs.read(answer) {
                    self.publish(Update::Songs { songs, missing });
                }
                if !is_over {
                    // The queue may have changed meanwhile, or is to be read in the older way.
                    if let Some(view) = self.machine.live().shown().cloned() {
                        self.follow(&view);
                    }
                }
            }
            Answer::Queues { changed, etag } => {
                self.queues.answered(etag);
                if let Some(queues) = changed {
                    self.publish(Update::Queues(queues));
                }
            }
            Answer::NoQueues => self.queues.failed(self.clock.steady()),
            // An older answer may come after a newer one.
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
            Answer::SongsRead { read, ids } => self.handle(Event::SongsRead { read, ids }),
            Answer::Lease(view) => self.handle(Event::LeaseRead(view)),
            Answer::Unauthorized => self.handle(Event::Unauthorized),
        }
    }

    fn timer(&mut self) {
        let now = self.clock.steady();
        // The sleep may end a moment early.
        let Some(due) = self.wake_at.filter(|due| *due <= now) else { return };
        self.wake_at = None;
        let wall = self.clock.wall_ms();
        let gap = self.wall.observe(now, wall) || now.since(due) >= LATE_MS;
        self.handle(if gap { Event::Slept } else { Event::Time });
    }

    /// Says whether this computer stood still, by Segno's clock.
    fn segno_time(&mut self, time_ms: u64) -> bool {
        let gap = self.segno.observe(self.clock.steady(), time_ms);
        if gap {
            tracing::info!("this computer stood still for a while");
            self.handle(Event::Slept);
        }
        gap
    }

    async fn quit(&mut self, answers: &mut mpsc::UnboundedReceiver<Answer>) {
        self.save();
        self.handle(Event::LetGo);
        let ratings_until = Instant::now() + RATINGS_TIMEOUT;
        let settle = async {
            loop {
                let rates = self.ratings.on_their_way() && Instant::now() < ratings_until;
                if self.machine.has_let_go() && !rates {
                    break;
                }
                let wait = self.wake_at.map(|time| Duration::from_millis(time.since(self.clock.steady())));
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
        self.handle(Event::Ends);
        if let Some(push) = self.push.take() {
            let _ = time::timeout(CLOSE_TIMEOUT, push.quit()).await;
        }
        // Whoever waits for the end wants the sound device free and hears nothing more from the player.
        self.player = None;
    }
}

/// A refused token ends the session, whatever was asked.
fn otherwise(error: &Error, answer: Answer) -> Answer {
    if error.code() == Some(&Code::Unauthorized) { Answer::Unauthorized } else { answer }
}

/// Says nothing when nothing changed or Segno did not answer: the next poll asks again.
async fn poll(
    http: Http,
    mut etag: Option<String>,
    asked_after: u64,
    answers: mpsc::UnboundedSender<Answer>,
) {
    let read = async {
        let changed: Option<serde::de::IgnoredAny> =
            http.get_changed("queues?station=all", &mut etag).await?;
        if changed.is_none() {
            return Ok(None);
        }
        http.get("live").await.map(Some)
    };
    let answer = match read.await {
        Ok(Some(view)) => Answer::Changed { etag, asked_after, view },
        Err(Error::Refused { code: Code::Unauthorized, .. }) => Answer::Unauthorized,
        Ok(None) | Err(_) => return,
    };
    let _ = answers.send(answer);
}

async fn call(http: Http, id: String, press: Press, answers: mpsc::UnboundedSender<Answer>) {
    let (path, body) = commands::request(&press, &id);
    let answer = match http.post(path, &body).await {
        Ok(answer) => Ok(answer),
        Err(Error::Refused { code: Code::Unauthorized, .. }) => {
            let _ = answers.send(Answer::Unauthorized);
            return;
        }
        Err(Error::Refused { code: Code::IndexMismatch, problem }) => {
            let queue = serde_json::from_value::<Queue>(problem["current"].clone());
            Err(queue.map_or(Failure::Refused(Code::IndexMismatch), |queue| {
                Failure::Changed(QueueList::of(&queue))
            }))
        }
        Err(Error::Refused { code, .. }) => Err(Failure::Refused(code)),
        // An answer nobody can read says as little as none.
        Err(Error::NoAnswer(_) | Error::NotSegno | Error::Unexpected(_)) => Err(Failure::NoAnswer),
    };
    let _ = answers.send(Answer::Command { id, answer });
}

/// The time of day of a moment, or of now.
fn wall_time(clock: &dyn Clock, moment: Option<Steady>) -> Timestamp {
    let ago = moment.map_or(0, |moment| clock.steady().since(moment));
    let ms = i64::try_from(clock.wall_ms().saturating_sub(ago)).unwrap_or_default();
    Timestamp::from_millisecond(ms).unwrap_or_default()
}

/// Segno itself does not take this request (§2.3). Everything else may pass: an outage, a proxy, too many requests.
fn is_rejection(error: &Error) -> bool {
    match error.code() {
        Some(Code::InvalidRequest) => true,
        Some(Code::Other(code)) => code == "payload_too_large",
        _ => false,
    }
}

fn failure(error: Error) -> WriteFailure {
    match error {
        Error::NoAnswer(_)
        | Error::NotSegno
        | Error::Unexpected(_)
        | Error::Refused { code: Code::Unavailable, .. } => WriteFailure::NoAnswer,
        Error::Refused { code: Code::VersionConflict | Code::IndexMismatch, mut problem } => {
            serde_json::from_value(problem["current"].take())
                .map_or(WriteFailure::NoAnswer, WriteFailure::Conflict)
        }
        Error::Refused { code, .. } => {
            if !matches!(code, Code::LeaseLost | Code::NotFound) {
                // Not possible by the contract. Writing it again would not help.
                tracing::error!(?code, "a playback write was refused");
            }
            WriteFailure::Lost
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::{
        clock::SystemClock,
        device::{Device, DeviceKind},
        files::test_folder,
    };

    /// Counts how often it was stopped.
    struct Silent(Arc<Mutex<u32>>);

    impl Player for Silent {
        fn send(&self, command: Command) {
            *self.0.lock().unwrap() += u32::from(matches!(command, Command::Stop));
        }
    }

    #[test]
    fn only_segno_itself_rejects_plays() {
        let refused = |code| Error::Refused { code, problem: serde_json::Value::Null };
        for code in [Code::InvalidRequest, Code::Other("payload_too_large".into())] {
            assert!(is_rejection(&refused(code)));
        }
        for code in [Code::Unavailable, Code::NotFound, Code::RateLimited, Code::Other("400".into())] {
            assert!(!is_rejection(&refused(code)));
        }
        assert!(!is_rejection(&Error::NoAnswer("timeout".into())));
        assert!(!is_rejection(&Error::NotSegno));
    }

    /// The music goes on: only Segno itself can take the lease back.
    #[test]
    fn a_401_that_is_not_segnos_is_no_answer_to_a_write() {
        assert!(matches!(failure(Error::NotSegno), WriteFailure::NoAnswer));
    }

    /// REQ-QLT-03.
    #[tokio::test]
    async fn a_mistake_in_the_machine_stops_the_music_and_not_the_app() {
        let device = Device {
            install_id: "i".into(),
            name: "PC".into(),
            platform: "linux".into(),
            model: None,
            app: "segno-linux".into(),
            app_name: "Segno".into(),
            app_version: "0".into(),
            kind: DeviceKind::Desktop,
            player: true,
        };
        let folder = test_folder("driver");
        let account = Account {
            folder: folder.clone(),
            cache: folder.join("cache"),
            server_id: "s".into(),
            user_id: "u".into(),
        };
        let (inputs, receiver) = mpsc::unbounded_channel();
        let (sender, mut updates) = mpsc::unbounded_channel();
        let http = Http::new("127.0.0.1:1", &device).unwrap();
        let runtime = tokio::runtime::Handle::current();
        let library = Library::new(http, folder.join("covers"), runtime, inputs.clone());
        let stops = Arc::new(Mutex::new(0));
        let player: Box<dyn Player> = Box::new(Silent(stops.clone()));
        let clock = Arc::new(SystemClock::default());
        let driver = tokio::spawn(run(library, account, clock, 1, Some(player), receiver, sender));
        for _ in 0..=MOST_RESTARTS {
            inputs.send(Input::Mistake).unwrap();
        }
        let (done, _wait) = blocking::channel();
        inputs.send(Input::Quit(done)).unwrap();
        driver.await.unwrap();
        let mut notices = 0;
        while let Some(update) = updates.recv().await {
            notices += u32::from(matches!(update, Update::Notice(Notice::Internal)));
        }
        // One more stop at the end, from quitting.
        assert_eq!((notices, *stops.lock().unwrap()), (MOST_RESTARTS + 1, MOST_RESTARTS + 2));
    }
}
