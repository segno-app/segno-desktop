//! Every rule about the queue, the lease, pauses and colours, as a pure state machine: no clock, network or sound.

mod adding;
pub mod edit;
pub mod holder;
pub mod lane;
pub mod link;
pub mod list;
pub mod live;
pub mod plays;

#[cfg(test)]
pub use list::tests::answer as list_answer;
use std::collections::VecDeque;

use crate::{
    api::{
        self, Action, CommandAnswer, LastPlayer, LiveView, Queue, QueueCommand, QueueWithSongs, Repeat,
        ResumePoint, Time,
    },
    player,
};
use adding::Adding;
pub use adding::ReadId;
use edit::Songs;
use holder::{CallId, Grant, Here, Holder, Place, ReadFailure, Sound, Write, WriteFailure};
use lane::{AddFailure, Awaits, Failure, Lane, Notice, Outcome, Press, PressId, QueueList};
use link::{Connection, Link, Why};
use live::{Anchor, Live, Source};
use plays::Verdict;

/// Steady milliseconds: they never jump and also count while the computer sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Steady(pub u64);

impl Steady {
    pub fn since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

#[derive(Debug)]
pub enum Event {
    /// The app starts, or the user presses Try Again.
    Connect,
    /// The network came back.
    Woke,
    /// The computer slept or stood still for a while.
    Slept,
    /// The app quits, or the computer is about to sleep.
    LetGo,
    /// The app ends now: what is not certain yet is decided.
    Ends,
    /// The time asked for with `Effect::WakeAt` has come.
    Time,
    /// A ping on the push channel.
    Heard,
    Frame {
        id: u64,
        frame: Frame,
    },
    /// The push channel ended or could not be opened.
    Closed {
        code: Option<u16>,
        why: Why,
    },
    Press(PressId, Press),
    /// The answer to `Effect::Call` with this id.
    Answer {
        id: String,
        answer: Result<CommandAnswer, Failure>,
    },
    /// The answer to `Effect::ReadQueue`.
    QueueRead {
        call: CallId,
        answer: Result<Box<QueueWithSongs>, ReadFailure>,
    },
    /// The answer to `Effect::Write`.
    Written {
        call: CallId,
        answer: Result<Box<Queue>, WriteFailure>,
    },
    /// The answer to `Effect::ReadLease`.
    /// `None` without an answer.
    LeaseRead(Option<Box<LiveView>>),
    /// The answer to `Effect::ReadSongs`.
    SongsRead {
        read: ReadId,
        ids: Result<Vec<String>, AddFailure>,
    },
    Player(player::Event),
    /// Segno refused the token on any request.
    Unauthorized,
    /// The answer to `Effect::PollLive`, when something had changed.
    LiveRead {
        asked_after: u64,
        view: Box<LiveView>,
    },
}

/// An event of the push channel (§11.2).
#[derive(Debug)]
pub enum Frame {
    Hello {
        heartbeat_ms: u64,
        /// What this computer is called at Segno.
        device_id: String,
    },
    Command {
        command: Box<QueueCommand>,
        sent: Option<Time>,
    },
    Live(Box<LiveView>),
    /// `command.done`, or `command.failed` with its reason.
    Result {
        command_id: String,
        result: Result<(), String>,
    },
    /// The library, a rating or a resume point changed. The machine has no use for it.
    News(News),
    /// One this version does not use.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// Something that pages show may have changed. The generation is another one when songs or files did.
    Library {
        generation: Option<String>,
    },
    /// Segno has computed the waveforms of these songs, which this computer asked for.
    Waveforms(Vec<String>),
    /// The list of queues changed, or one of them.
    Queues,
    /// Events were missed: anything may have changed.
    All,
    /// Where the user left this album, or `None` when it is no longer left anywhere.
    Resume {
        album_id: String,
        point: Option<Box<ResumePoint>>,
    },
    Rated {
        album_id: String,
        rating: u8,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Opens a new push channel in place of the old one, and asks for what was missed after this event.
    OpenPush {
        since: Option<u64>,
    },
    DropPush,
    /// Sends `Time` at this moment. It replaces the time asked for before.
    WakeAt(Steady),
    /// Reads the queues and, when they changed, the live view (§11.3).
    PollLive {
        asked_after: u64,
    },
    /// Sends a press to Segno.
    Call {
        id: String,
        press: Press,
    },
    /// Reads a queue with its songs.
    ReadQueue {
        call: CallId,
        queue_id: String,
    },
    /// Reads which songs these are, to add them to the queue.
    ReadSongs {
        read: ReadId,
        of: Songs,
    },
    Write {
        call: CallId,
        write: Write,
    },
    /// Reads the live view for a lease of this computer that nobody here knows.
    ReadLease,
    Sound(Sound),
    /// A play for the outbox (§9.2).
    Play(Verdict),
    Notify(Notice),
    /// The visible page may be out of date.
    ReadPageAgain,
    ShowConnection(Connection),
    /// The live view changed: `Live::shown` has it.
    ShowLive,
    /// What became of a press. It comes last in a step, after what it is about.
    Pressed {
        id: PressId,
        outcome: Outcome,
    },
}

/// The place of a seek is shown so long at most without an answer to it.
const AIM_MS: u64 = 10_000;
/// A press waits so long for the writes before it.
const BARRIER_MS: u64 = 2_000;
/// The command that belongs to a new lease may arrive after the live view that shows it.
const STRAY_MS: u64 = 2_000;
/// The station that follows a queue comes at most so long after its end is written.
const STATION_MS: u64 = 6_000;
/// A command lives so long (§7.9.8).
const COMMAND_MS: u64 = 5_000;
/// A press that Segno has carried out waits so long for the view that shows it.
const VIEW_MS: u64 = 10_000;

/// Segno's view shows this computer as the player while nothing plays here.
#[derive(Debug, Default, PartialEq)]
enum Stray {
    #[default]
    No,
    Since(Steady),
    /// Looked after. The same view is not looked at again.
    Asked,
}

/// A press that waits, and for an edit the live queue when it was pressed.
#[derive(Debug)]
struct Held {
    at: Steady,
    /// `None`: the core made it itself.
    of: Option<PressId>,
    press: Press,
    seen: QueueList,
    /// This computer was paused after it, see `Press::PauseHere`.
    not_here: bool,
}

/// A press that Segno has carried out, and that the view does not show yet.
#[derive(Debug)]
struct Answered {
    of: PressId,
    at: Steady,
    awaits: Awaits,
    /// The start here that it brought, see `Holder::start`. It is over when that ends or a newer one takes its place.
    start: Option<u64>,
}

#[derive(Debug)]
pub struct Machine {
    link: Link,
    live: Live,
    lane: Lane,
    holder: Holder,
    /// Presses for Segno that wait until it knows what happened here (REQ-PLY-03).
    held: VecDeque<Held>,
    /// Before those: what the user added while its songs, or those of something before it, are still read.
    adding: Adding,
    /// The queue as Segno answered an edit, until the live view has it too. The next addition is for this one.
    answered: Option<Box<Queue>>,
    /// Commands for a lease whose answer is still on its way: the push channel can be faster.
    early: Vec<(Steady, QueueCommand, Option<Time>)>,
    /// Presses that only wait for the view.
    unseen: Vec<Answered>,
    /// The presses that this step has ended.
    over: Vec<(PressId, Outcome)>,
    stray: Stray,
    /// The moment last asked for with `Effect::WakeAt`.
    wakes_at: Option<Steady>,
    /// The newest event of any kind, for `since` (§11.1).
    newest: Option<u64>,
    /// `hello` came, its live view not yet.
    awaits_view: bool,
    aim: Option<Aim>,
    /// This computer was paused between the last song and the station that Segno starts after it.
    no_station: Option<Steady>,
    /// The live queue that the waiting edits were last compared with.
    queue_id: Option<String>,
    /// What the app was told last.
    told: Option<String>,
}

/// Where a seek for another device goes. It is shown until Segno's view follows.
#[derive(Debug)]
struct Aim {
    of: Option<PressId>,
    ms: u64,
    at: Steady,
    queue_id: String,
    song_id: Option<String>,
    version: u64,
}

/// What the player's buttons and lines go by, the same in every app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// At the end of the queue Segno would refuse Next.
    pub can_go_next: bool,
    /// Previous and the seek bar. A queue that ran to its end has neither.
    pub can_go_back: bool,
    /// The device that the music is on its way to, from the press until Segno says how it went.
    pub moving_to: Option<String>,
    /// See `LiveView::lost`.
    pub lost: Option<LastPlayer>,
}

impl Machine {
    pub fn new(seed: u64) -> Self {
        Self {
            link: Link::new(seed),
            live: Live::default(),
            lane: Lane::new(seed),
            holder: Holder::new(String::new()),
            held: VecDeque::new(),
            adding: Adding::default(),
            answered: None,
            early: Vec::new(),
            unseen: Vec::new(),
            over: Vec::new(),
            stray: Stray::No,
            wakes_at: None,
            newest: None,
            awaits_view: false,
            aim: None,
            no_station: None,
            queue_id: None,
            told: None,
        }
    }

    pub fn live(&self) -> &Live {
        &self.live
    }

    /// What plays on this computer, for the time until Segno's view shows it too.
    pub fn here(&self) -> Option<Here> {
        let lease = self.live.view().and_then(|view| view.queue.as_ref()?.lease.as_ref());
        let is_elsewhere = lease.is_some_and(|lease| !self.holder.is_own(&lease.device_id));
        let shown = self.live.shown().and_then(|view| view.queue.as_ref());
        self.holder.here(shown).filter(|here| here.playing || !is_elsewhere)
    }

    /// The place to show for the queue of `Live::shown`.
    pub fn place(&self) -> Option<Anchor> {
        let mut place = self.live.shown_anchor()?;
        let shown = self.live.shown().and_then(|view| view.queue.as_ref());
        if let Some(ms) = shown.and_then(|queue| self.holder.waits_at(queue)) {
            (place.position_ms, place.running) = (ms, false);
        }
        let aimed = self.aim.as_ref().map(|aim| Anchor { position_ms: aim.ms, at: aim.at, ..place });
        Some(aimed.unwrap_or(place))
    }

    /// The newest press for that may still wait here.
    fn moving_to(&self) -> Option<&str> {
        let held = self.held.iter().rev().find_map(|held| match &held.press {
            Press::Transfer { device_id } => Some(device_id.as_str()),
            _ => None,
        });
        held.or_else(|| self.lane.moving_to())
    }

    pub fn facts(&self) -> Facts {
        let moving_to = self.moving_to().map(String::from);
        let lost = self.live.shown().and_then(|view| view.lost(self.holder.own_id())).cloned();
        let queue = self.live.shown().and_then(|view| view.queue.as_ref());
        let Some(queue) = queue.filter(|queue| !queue.items.is_empty()) else {
            return Facts { moving_to, lost, ..Facts::default() };
        };
        let here = self.here();
        let goes = here.is_some() || !queue.finished;
        // While the shown list does not have the song, the queue here says what comes next.
        let index = here.and_then(|here| here.index.or(self.holder.index())).unwrap_or(queue.current_index);
        // A DJ's queue goes on for ever.
        let follows = index + 1 < queue.items.len() || queue.station.is_some() || queue.repeat == Repeat::All;
        Facts { can_go_next: goes && follows, can_go_back: goes, moving_to, lost }
    }

    /// Nothing plays here, and Segno knows it.
    pub fn has_let_go(&self) -> bool {
        self.holder.is_following() && !self.lane.is_waiting()
    }

    /// Every press that has no outcome yet.
    pub fn presses(&self) -> impl Iterator<Item = PressId> {
        let held = self.held.iter().filter_map(|held| held.of);
        let unseen = self.unseen.iter().map(|answered| answered.of);
        held.chain(self.adding.presses())
            .chain(self.lane.presses())
            .chain(self.holder.presses())
            .chain(unseen)
    }

    fn end(&mut self, of: impl IntoIterator<Item = PressId>, outcome: Outcome) {
        self.over.extend(of.into_iter().map(|of| (of, outcome)));
    }

    /// Nothing that has not gone out yet is wanted any more.
    fn give_up_waiting(&mut self) {
        let held = std::mem::take(&mut self.held).into_iter().filter_map(|held| held.of);
        self.end(held, Outcome::GivenUp);
        let added = self.adding.clear();
        self.end(added, Outcome::GivenUp);
    }

    /// Ends the waiting presses that `is_over` says so about.
    fn give_up(&mut self, is_over: impl Fn(&Press) -> bool) {
        let mut gone = Vec::new();
        self.held.retain(|held| {
            let is_over = is_over(&held.press);
            gone.extend(held.of.filter(|_| is_over));
            !is_over
        });
        self.end(gone, Outcome::GivenUp);
    }

    /// Ends the presses that the view shows by now. One whose view does not come was carried out all the same.
    fn seen(&mut self, now: Steady) {
        let (queue, awaits_view) = (self.live.queue(), self.awaits_view);
        let is_seen = |answered: &mut Answered| {
            now.since(answered.at) >= VIEW_MS
                || match &answered.awaits {
                    Awaits::FirstView => !awaits_view,
                    Awaits::Queue { id, version } => {
                        queue.is_some_and(|queue| queue.id == *id && queue.version >= *version)
                    }
                }
        };
        let seen: Vec<_> = self.unseen.extract_if(.., is_seen).map(|answered| answered.of).collect();
        self.end(seen, Outcome::Done);
    }

    pub fn handle(&mut self, now: Steady, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        match event {
            Event::Connect => self.link(now, link::Event::Connect, &mut effects),
            Event::Woke => {
                self.link(now, link::Event::Woke, &mut effects);
                self.hold(&mut effects, |holder, out| holder.check(now, out));
            }
            Event::Slept => {
                // It comes in place of the timer, so everything that fell due during the sleep is done here.
                self.wakes_at = None;
                self.link(now, link::Event::Woke, &mut effects);
                self.give_up_waiting();
                self.early.clear();
                let from = self.lane.slept(now);
                self.lane(now, from, &mut effects);
                self.hold(&mut effects, |holder, out| {
                    holder.slept(now, out);
                    holder.time(now, out);
                });
            }
            Event::LetGo => {
                self.give_up_waiting();
                self.lane.pause_here();
                self.hold(&mut effects, |holder, out| holder.let_go(now, out));
            }
            Event::Time => {
                self.wakes_at = None;
                self.link(now, link::Event::Time, &mut effects);
                let from = self.lane.time(now, self.is_silent());
                self.lane(now, from, &mut effects);
                self.hold(&mut effects, |holder, out| holder.time(now, out));
            }
            Event::Ends => self.hold(&mut effects, |holder, out| holder.ends(now, out)),
            Event::Heard => self.link(now, link::Event::Heard, &mut effects),
            Event::Closed { code, why } => self.link(now, link::Event::Closed { code, why }, &mut effects),
            Event::Unauthorized => self.link(now, link::Event::Unauthorized, &mut effects),
            Event::Frame { id, frame } => self.frame(now, id, frame, &mut effects),
            Event::LiveRead { asked_after, view } => {
                self.offer(now, Source::Read { asked_after }, *view, &mut effects);
            }
            #[cfg(test)]
            Event::Press(_, Press::Jump { song_id, .. }) if song_id == "a mistake" => panic!("a mistake"),
            Event::Press(id, press) => self.press(now, id, press, &mut effects),
            Event::Answer { id, answer } => {
                if let Ok(CommandAnswer { outcome: api::Outcome::Applied, queue: Some(queue), .. }) = &answer
                    && self.lane.owns(&id)
                    && self.live.queue().is_none_or(|live| is_newer(queue, live))
                {
                    self.answered = Some(queue.clone());
                }
                let from = self.lane.answer(now, &id, answer);
                self.lane(now, from, &mut effects);
            }
            Event::QueueRead { call, answer } => {
                self.hold(&mut effects, |holder, out| {
                    holder.read(now, call, answer.map(|queue| *queue), out)
                });
            }
            Event::Written { call, answer } => {
                let queue = answer.as_deref().ok().cloned();
                self.hold(&mut effects, |holder, out| {
                    holder.written(now, call, answer.map(|queue| *queue), out)
                });
                // From now on the view is shown again, and it must not still say that this computer plays.
                if self.holder.is_following()
                    && let Some(queue) = queue
                    && self.live.written(now, queue)
                {
                    effects.push(Effect::ShowLive);
                }
            }
            Event::SongsRead { read, ids } => self.adding.answer(read, &ids),
            Event::Player(event) => self.hold(&mut effects, |holder, out| holder.heard(now, &event, out)),
            Event::LeaseRead(Some(view)) => self.lease_read(now, &view, &mut effects),
            Event::LeaseRead(None) if self.stray == Stray::Asked => self.stray = Stray::Since(now),
            Event::LeaseRead(None) => {}
        }
        if !self.early.is_empty() && !self.lane.is_waiting() {
            for (arrived, command, sent) in std::mem::take(&mut self.early) {
                if now.since(arrived) < COMMAND_MS {
                    self.command(now, command, sent, &mut effects);
                }
            }
        }
        self.go_on(now, &mut effects);
        self.hold(&mut effects, |holder, out| holder.settle(now, out));
        // The station comes only after Segno knows of the end.
        if self.no_station.is_some() && self.holder.is_finishing() {
            self.no_station = Some(now);
        }
        if self.live.let_go(now, self.holder.here(None).is_some_and(|here| here.playing)) {
            effects.push(Effect::ShowLive);
        }
        self.seen(now);
        self.aim(now, &mut effects);
        let moving_to = self.moving_to().map(String::from);
        if moving_to != self.told {
            self.told = moving_to;
            effects.push(Effect::ShowLive);
        }
        let held = self.held.front().filter(|_| self.holder.is_unsettled());
        let stray = if let Stray::Since(time) = self.stray { Some(Steady(time.0 + STRAY_MS)) } else { None };
        let others = [
            self.holder.next_time(now),
            held.map(|held| Steady(held.at.0 + BARRIER_MS)),
            stray,
            self.live.next_time(),
            self.aim.as_ref().map(|aim| Steady(aim.at.0 + AIM_MS)),
            self.unseen.iter().map(|answered| Steady(answered.at.0 + VIEW_MS)).min(),
        ];
        let own = [self.link.next_time(now), self.lane.next_time()];
        let next = own.into_iter().chain(others).flatten().min();
        if let Some(time) = next.filter(|_| next != self.wakes_at) {
            self.wakes_at = next;
            effects.push(Effect::WakeAt(time));
        }
        effects.extend(self.over.drain(..).map(|(id, outcome)| Effect::Pressed { id, outcome }));
        effects
    }

    /// Lets go of a seek that Segno's view shows by now, that failed, or that nobody answered.
    fn aim(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        let queue = self.live.queue();
        let is_seeking = self.lane.is_seeking();
        let ended = &self.over;
        let over = self.aim.take_if(|aim| {
            let failed = ended.iter().any(|(id, outcome)| Some(*id) == aim.of && *outcome != Outcome::Done);
            let same_song = queue.filter(|queue| queue.id == aim.queue_id && song(queue) == aim.song_id);
            // With several seeks in a row, a newer version may only show the first of them.
            let shows_it = same_song.is_none_or(|queue| queue.version != aim.version && !is_seeking);
            failed || now.since(aim.at) >= AIM_MS || shows_it
        });
        if over.is_some() {
            effects.push(Effect::ShowLive);
        }
    }

    fn frame(&mut self, now: Steady, id: u64, frame: Frame, effects: &mut Vec<Effect>) {
        if let Frame::Hello { heartbeat_ms, device_id } = frame {
            self.newest = Some(id);
            self.awaits_view = true;
            self.holder.is_called(device_id);
            self.link(now, link::Event::Hello { heartbeat_ms }, effects);
            // A `stop` may have been missed.
            return self.hold(effects, |holder, out| holder.check(now, out));
        }
        self.newest = self.newest.max(Some(id));
        self.link(now, link::Event::Heard, effects);
        match frame {
            Frame::Live(view) => {
                let first = std::mem::replace(&mut self.awaits_view, false);
                let source = if first { Source::Connected { event: id } } else { Source::Push { event: id } };
                self.offer(now, source, *view, effects);
            }
            Frame::Result { command_id, result } => {
                let from = self.lane.result(&command_id, result, self.is_silent());
                self.lane(now, from, effects);
            }
            Frame::Command { command, sent } => self.command(now, *command, sent, effects),
            Frame::Hello { .. } | Frame::News(_) | Frame::Other => {}
        }
    }

    fn press(&mut self, now: Steady, id: PressId, press: Press, effects: &mut Vec<Effect>) {
        if press == Press::PauseHere {
            self.pause_here(now, effects);
            return self.end([id], Outcome::Done);
        }
        let press = if press == Press::PlayHere && self.holder.plays() {
            // Only a Play On that has no answer yet is to be taken back.
            if self.moving_to().is_none() {
                return self.end([id], Outcome::Done);
            }
            press
        } else {
            self.whole(press)
        };
        if press == Press::Pause {
            self.lane.pause_here();
            self.give_up(Press::can_start);
        } else if press.can_start() {
            self.holder.forget_pause();
            self.no_station = None;
        }
        if self.leaves_the_queue(&press) {
            let added = self.adding.clear();
            self.end(added, Outcome::GivenUp);
        }
        let mut done = false;
        self.hold(effects, |holder, out| done = holder.press(now, id, &press, out));
        let pauses_already =
            press == Press::Pause && !self.lane.is_waiting() && self.holder.pauses_already(now);
        if done {
            return;
        }
        if pauses_already {
            return self.end([id], Outcome::Done);
        }
        match self.held(now, Some(id), press) {
            Held { press: Press::Edit(edit), seen, .. }
                if edit.songs().is_some_and(|songs| songs.is_read_first() || !self.adding.is_empty()) =>
            {
                self.adding.add(id, edit, seen);
            }
            held => self.put(now, held, effects),
        }
    }

    /// The user goes on to another queue, so what still waits to be added to this one is not wanted there.
    fn leaves_the_queue(&self, press: &Press) -> bool {
        match press {
            Press::New | Press::Load { .. } => true,
            Press::Switch { queue_id, .. } => self.live.queue().is_none_or(|queue| queue.id != *queue_id),
            _ => false,
        }
    }

    /// To the presses for Segno.
    fn put(&mut self, now: Steady, held: Held, effects: &mut Vec<Effect>) {
        // There is nothing to add to yet. An empty queue does not start to play.
        let adds = matches!(&held.press, Press::Edit(edit) if edit.adds());
        let made = self.held.iter().any(|held| held.press == Press::New) || self.lane.makes_queue();
        if adds && !made && self.live.view().is_some() && self.newest_queue().is_none() {
            self.held.push_back(self.held(now, None, Press::New));
        }
        self.held.push_back(held);
        if self.holder.is_unsettled() {
            self.hold(effects, |holder, out| holder.hurry(now, out));
        }
    }

    /// What was added first goes out once its songs are known, and the next one after Segno's answer: each gets the whole
    /// time for it.
    fn add(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        let adds = |held: &Held| matches!(&held.press, Press::Edit(edit) if edit.adds());
        while !self.lane.is_adding()
            && !self.held.iter().any(adds)
            && let Some(next) = self.adding.next()
        {
            let (id, next) = next;
            let (mut edit, mut seen) = match next {
                Ok(next) => next,
                Err(why) => {
                    effects.push(Effect::Notify(Notice::NotAdded(why)));
                    self.end([id], Outcome::Failed);
                    continue;
                }
            };
            // The list may be another one by now, also through what was added before.
            let list = self.newest_queue().map(QueueList::of).unwrap_or_default();
            if edit.has_place() && seen != list {
                let Some(again) = seen.again(&edit, &list) else {
                    effects.push(Effect::Notify(Notice::QueueChanged));
                    self.end([id], Outcome::Failed);
                    continue;
                };
                (edit, seen) = (again, list);
            }
            self.put(
                now,
                Held { at: now, of: Some(id), press: Press::Edit(edit), seen, not_here: false },
                effects,
            );
        }
        let reads = self.adding.reads().into_iter();
        effects.extend(reads.map(|(read, of)| Effect::ReadSongs { read, of }));
    }

    /// Nothing that was wanted until now starts here any more. Presses that may be for another device still go out.
    fn pause_here(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        let own_id = self.holder.own_id().to_owned();
        self.give_up(|press| press.starts_only_here(&own_id));
        self.held.iter_mut().for_each(|held| held.not_here = true);
        let from = self.lane.pause_only_here(&own_id);
        self.lane(now, from, effects);
        self.hold(effects, |holder, out| holder.pause_only_here(now, out));
        let follows = self.live.view().is_some_and(|view| {
            view.end_of_queue.is_some() && view.queue.as_ref().is_some_and(|queue| queue.finished)
        });
        self.no_station = (follows || self.holder.is_finishing()).then_some(now);
    }

    /// The station that Segno starts by itself, after a pause that came before it.
    fn refuses(&mut self, now: Steady, command: &QueueCommand) -> bool {
        let is_station =
            command.action == Action::Switch && command.from.is_none() && command.lease.is_some();
        is_station && self.no_station.take().is_some_and(|at| now.since(at) < STATION_MS)
    }

    fn command(&mut self, now: Steady, command: QueueCommand, sent: Option<Time>, effects: &mut Vec<Effect>) {
        if self.lane.is_waiting() && !self.holder.knows(&command) {
            return self.early.push((now, command, sent));
        }
        let here = self.holder.plays() || command.lease.is_some();
        if !here
            && !matches!(command.action, Action::Stop | Action::Items)
            && self.lane.owns(&command.command_id)
        {
            // Segno took this computer for the player, which it is no longer. A new press needs a new id (§7.9.5).
            let Some(back) = self.lane.take_back(&command.command_id) else { return };
            if back.press == Press::Pause {
                // Nothing plays here, so it has what it wanted.
                self.end(back.of, Outcome::Done);
            } else if back.is_wanted && self.holder.is_leaving() {
                let held = Held { not_here: back.not_here, ..self.held(now, back.of, back.press) };
                self.held.push_front(held);
            } else {
                self.end(back.of, Outcome::GivenUp);
            }
            return;
        }
        let refuses = self.refuses(now, &command);
        self.hold(effects, |holder, out| {
            holder.command(now, command, sent, out);
            if refuses {
                holder.refuse_start(now, out);
            }
        });
    }

    /// A lease nobody here knows, for example because its answer was lost, is given back.
    fn lease_read(&mut self, now: Steady, view: &LiveView, effects: &mut Vec<Effect>) {
        let queue = view.queue.as_ref();
        let lease = queue.and_then(|queue| queue.lease.as_ref()).filter(|lease| self.holder.is_ours(lease));
        let grant = queue.zip(lease).and_then(|(queue, lease)| Grant::new(lease, &queue.id));
        if let Some(grant) = grant.filter(|_| self.is_idle()) {
            let place = view.queue.as_ref().and_then(place);
            self.hold(effects, |holder, out| holder.unwanted(now, grant, place, out));
        }
    }

    fn held(&self, at: Steady, of: Option<PressId>, press: Press) -> Held {
        let is_edit = matches!(press, Press::Edit(_));
        let queue = self.live.queue().filter(|_| is_edit);
        Held { at, of, press, seen: queue.map(QueueList::of).unwrap_or_default(), not_here: false }
    }

    /// The live queue, as far as this computer knows it.
    fn newest_queue(&self) -> Option<&Queue> {
        self.answered.as_deref().or(self.live.queue())
    }

    fn is_idle(&self) -> bool {
        self.holder.is_following() && !self.lane.is_waiting() && self.held.is_empty()
    }

    /// What follows from everything that happened.
    fn go_on(&mut self, now: Steady, effects: &mut Vec<Effect>) {
        let queue_id = self.newest_queue().map(|queue| queue.id.clone());
        if let Some(queue_id) = queue_id.filter(|queue_id| self.queue_id.as_ref() != Some(queue_id)) {
            let over = self.lane.queue_changed(&queue_id);
            self.lane(now, over, effects);
            let added = self.adding.queue_changed(&queue_id);
            if !added.is_empty() {
                effects.push(Effect::Notify(Notice::QueueChanged));
            }
            self.end(added, Outcome::Failed);
            self.queue_id = Some(queue_id);
        }
        self.add(now, effects);
        while let Some(Held { at, .. }) = self.held.front()
            && (!self.holder.is_unsettled() || now.since(*at) >= BARRIER_MS)
            && let Some(Held { of, press, seen, not_here, .. }) = self.held.pop_front()
        {
            // A finished queue has no song to seek in (§7.7). Segno would take it up again at its last one.
            let is_over = !self.lane.is_waiting()
                && self.live.shown().and_then(|view| view.queue.as_ref()).is_some_and(|queue| queue.finished);
            if is_over && matches!(press, Press::Seek { .. } | Press::Previous) {
                self.end(of, Outcome::GivenUp);
                continue;
            }
            if let (Press::Seek { position_ms }, Some(queue)) = (&press, self.live.queue()) {
                let (queue_id, song_id, version) = (queue.id.clone(), song(queue), queue.version);
                self.aim = Some(Aim { of, ms: *position_ms, at: now, queue_id, song_id, version });
                effects.push(Effect::ShowLive);
            }
            let from = match press {
                Press::Edit(edit)
                    if edit.has_place() && self.queue_id.as_ref().is_some_and(|id| !seen.is_of(id)) =>
                {
                    effects.push(Effect::Notify(Notice::QueueChanged));
                    self.end(of, Outcome::Failed);
                    continue;
                }
                Press::Edit(edit) => self.lane.edit(now, edit, seen),
                press => self.lane.press(now, press),
            };
            self.lane.newest_is(of, not_here);
            self.lane(now, from, effects);
        }
        let lease = self.live.queue().and_then(|queue| queue.lease.as_ref());
        let is_stray = lease.is_some_and(|lease| self.holder.is_ours(lease)) && self.is_idle();
        match self.stray {
            _ if !is_stray => self.stray = Stray::No,
            Stray::No => self.stray = Stray::Since(now),
            // Without a connection the view is old, and the next one starts this anew.
            Stray::Since(time) if !self.link.is_up() && now.since(time) >= STRAY_MS => {
                self.stray = Stray::Since(now)
            }
            Stray::Since(time) if now.since(time) >= STRAY_MS => {
                self.stray = Stray::Asked;
                effects.push(Effect::ReadLease);
            }
            Stray::Since(_) | Stray::Asked => {}
        }
    }

    fn hold(&mut self, effects: &mut Vec<Effect>, act: impl FnOnce(&mut Holder, &mut Vec<holder::Effect>)) {
        let mut out = Vec::new();
        act(&mut self.holder, &mut out);
        let start = self.holder.start();
        let is_over = |answered: &mut Answered| answered.start.is_some() && answered.start != start;
        let ended: Vec<_> = self.unseen.extract_if(.., is_over).map(|answered| answered.of).collect();
        // A newer start says nothing about the one before it.
        let told = start.is_none() && out.iter().any(|effect| matches!(effect, holder::Effect::Notify(_)));
        self.end(ended, if told { Outcome::Failed } else { Outcome::GivenUp });
        for effect in out {
            effects.push(match effect {
                holder::Effect::Read { call, queue_id } => Effect::ReadQueue { call, queue_id },
                holder::Effect::Write { call, write } => Effect::Write { call, write },
                holder::Effect::Sound(sound) => Effect::Sound(sound),
                holder::Effect::Play(verdict) => Effect::Play(verdict),
                holder::Effect::Notify(notice) => Effect::Notify(notice),
                holder::Effect::ShowPlace => Effect::ShowLive,
                holder::Effect::Press(press, of) => {
                    // Not by way of `press`: it is meant for Segno, whatever goes on here.
                    self.held.push_back(self.held(Steady(0), of, press));
                    continue;
                }
                holder::Effect::Over { of, outcome } => {
                    self.end([of], outcome);
                    continue;
                }
            });
        }
    }

    fn lane(&mut self, now: Steady, from: Vec<lane::Effect>, effects: &mut Vec<Effect>) {
        for effect in from {
            match effect {
                lane::Effect::Call { id, press } => effects.push(Effect::Call { id, press }),
                lane::Effect::Notify(notice) => effects.push(Effect::Notify(notice)),
                lane::Effect::Over { of, outcome } => self.end([of], outcome),
                lane::Effect::Answered { of, awaits } => {
                    self.unseen.push(Answered { of, at: now, awaits, start: None });
                }
                lane::Effect::Granted { lease, queue, wanted, pressed, of } => {
                    let grant = Grant::new(&lease, &queue.id);
                    // A newer start plays here, or this one is over already.
                    let is_late = |grant: &Grant| {
                        !wanted || self.holder.is_older(grant) || self.holder.is_over(grant, pressed)
                    };
                    let is_late = grant.as_ref().is_none_or(is_late);
                    if is_late {
                        self.end(of, Outcome::GivenUp);
                    }
                    let Some(grant) = grant else { continue };
                    if wanted && self.holder.is_older(&grant) {
                        continue;
                    }
                    self.hold(effects, |holder, out| {
                        let wanted = wanted && !holder.is_over(&grant, pressed);
                        if wanted && holder.goes_on(now, &grant, &queue) {
                            holder.granted_again(now, &queue, out)
                        } else if wanted {
                            holder.granted(now, grant, place(&queue), out)
                        } else {
                            holder.unwanted(now, grant, place(&queue), out)
                        }
                    });
                    if let Some(of) = of.filter(|_| !is_late) {
                        let awaits = Awaits::Queue { id: queue.id.clone(), version: queue.version };
                        self.unseen.push(Answered { of, at: now, awaits, start: self.holder.start() });
                    }
                }
            }
        }
    }

    fn is_silent(&self) -> bool {
        self.live.queue().is_none_or(|queue| queue.state != crate::api::QueueState::Playing)
    }

    /// Play on a queue that ran to its end starts it again (§7.7).
    fn whole(&self, press: Press) -> Press {
        match self.live.queue() {
            Some(queue) if matches!(press, Press::Play | Press::PlayHere) && queue.finished => {
                let here = press == Press::PlayHere;
                Press::Switch { queue_id: queue.id.clone(), index: Some(0), here }
            }
            _ => press,
        }
    }

    fn offer(&mut self, now: Steady, source: Source, view: LiveView, effects: &mut Vec<Effect>) {
        let is_first = matches!(source, Source::Connected { .. });
        if self.live.offer(now, source, view) {
            let live = self.live.queue();
            let is_over = |answered: &mut Box<Queue>| live.is_some_and(|live| !is_newer(answered, live));
            self.answered.take_if(|answered| is_first || is_over(answered));
            effects.push(Effect::ShowLive);
            if let Some(view) = self.live.view().cloned() {
                self.hold(effects, |holder, out| holder.seen(now, &view, out));
            }
        }
    }

    fn link(&mut self, now: Steady, event: link::Event, effects: &mut Vec<Effect>) {
        let (since, asked_after) = (self.newest, self.live.event());
        let from = self.link.handle(now, event);
        if from.contains(&link::Effect::Show(Connection::SignedOut)) {
            self.give_up_waiting();
            self.early.clear();
            let from = self.lane.signed_out();
            self.lane(now, from, effects);
            let unseen: Vec<_> = self.unseen.drain(..).map(|answered| answered.of).collect();
            self.end(unseen, Outcome::GivenUp);
            self.hold(effects, |holder, out| holder.signed_out(out));
        }
        effects.extend(from.into_iter().map(|effect| match effect {
            link::Effect::Open => Effect::OpenPush { since },
            link::Effect::Drop => Effect::DropPush,
            link::Effect::PollQueues => Effect::PollLive { asked_after },
            link::Effect::PollPage => Effect::ReadPageAgain,
            link::Effect::Show(connection) => Effect::ShowConnection(connection),
        }));
    }
}

fn is_newer(queue: &Queue, than: &Queue) -> bool {
    queue.id == than.id && queue.version > than.version
}

fn song(queue: &Queue) -> Option<String> {
    queue.items.get(queue.current_index).cloned()
}

/// Where a grant starts (§7.9.5). Not at `position_ms_at`: that clock already ran until the answer was written, and a new
/// song would begin a few milliseconds late (REQ-SND-02).
fn place(queue: &Queue) -> Option<Place> {
    Some(Place { index: queue.current_index, song_id: song(queue)?, ms: queue.position_ms })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The machine with the driver's rule for timers around it.
    struct Timed {
        machine: Machine,
        wake: Option<Steady>,
        shown: Vec<Effect>,
    }

    impl Timed {
        fn handle(&mut self, now: u64, event: Event) {
            for effect in self.machine.handle(Steady(now), event) {
                match effect {
                    Effect::WakeAt(at) => self.wake = Some(at),
                    effect => self.shown.push(effect),
                }
            }
        }

        /// Until this moment. A timer that comes 10 s too late is a sleep.
        fn wait(&mut self, mut now: u64, until: u64) {
            for _ in 0..100 {
                let Some(due) = self.wake.take_if(|due| due.0 <= until) else { return };
                now = now.max(due.0);
                self.handle(now, if now - due.0 >= 10_000 { Event::Slept } else { Event::Time });
            }
            panic!("it spins");
        }
    }

    /// REQ-DSK-06: whatever waited for an answer when the computer fell asleep.
    #[test]
    fn timers_go_on_after_a_sleep() {
        for (press, outcome) in [(None, ""), (Some(Press::Next), "sent"), (Some(Press::Next), "")] {
            let mut run = Timed { machine: with_queue(false), wake: Some(Steady(1_000)), shown: Vec::new() };
            run.handle(1_000, press.map_or(Event::Time, |press| Event::Press(PressId(1), press)));
            let call = run.shown.iter().find_map(|effect| match effect {
                Effect::Call { id, .. } => Some(id.clone()),
                _ => None,
            });
            if let (Some(id), "sent") = (call, outcome) {
                let answer = serde_json::json!({ "outcome": outcome, "target": { "deviceId": "p", "deviceName": "P" } });
                run.handle(1_100, Event::Answer { id, answer: Ok(serde_json::from_value(answer).unwrap()) });
            }
            run.shown.clear();
            run.wait(61_000, 61_000);
            assert!(run.shown.iter().any(|effect| matches!(effect, Effect::OpenPush { .. })));
            assert!(
                !run.shown.iter().any(|effect| matches!(effect, Effect::Notify(_) | Effect::Call { .. }))
            );
            // Nobody answers, so it tries again and again.
            run.shown.clear();
            run.wait(61_000, 300_000);
            let opened = run.shown.iter().filter(|effect| matches!(effect, Effect::OpenPush { .. })).count();
            assert!(opened >= 3, "{outcome}: {opened}");
            assert!(run.wake.is_some());
        }
    }

    fn with_queue(finished: bool) -> Machine {
        let json = serde_json::json!({ "queue": { "id": "q_1", "items": ["x", "y", "z", "a"], "currentIndex": 3, "positionMs": 0, "positionMsAt": 0,
            "version": 1, "state": "stopped", "finished": finished } });
        let mut machine = Machine::new(1);
        let hello = Frame::Hello { heartbeat_ms: 25_000, device_id: "me".into() };
        machine.handle(Steady(0), Event::Connect);
        machine.handle(Steady(0), Event::Frame { id: 1, frame: hello });
        let live = Frame::Live(Box::new(serde_json::from_value(json).unwrap()));
        machine.handle(Steady(0), Event::Frame { id: 2, frame: live });
        machine
    }

    #[test]
    fn play_on_a_finished_queue_starts_it_again() {
        let switch = |here| Press::Switch { queue_id: "q_1".into(), index: Some(0), here };
        let cases = [
            (true, Press::Play, switch(false)),
            (false, Press::Play, Press::Play),
            (true, Press::PlayHere, switch(true)),
            (false, Press::PlayHere, Press::PlayHere),
        ];
        for (finished, press, expected) in cases {
            let effects = with_queue(finished).handle(Steady(5), Event::Press(PressId(1), press));
            assert!(matches!(&effects[0], Effect::Call { press, .. } if *press == expected), "{effects:?}");
        }
    }

    #[test]
    fn play_here_changes_nothing_while_this_computer_plays() {
        assert_eq!(calls(&playing().handle(Steady(100), Event::Press(PressId(1), Press::PlayHere))), []);
    }

    #[test]
    fn play_here_takes_back_a_play_on_without_an_answer() {
        let mut machine = playing();
        let transfer = Press::Transfer { device_id: "phone".into() };
        let sent = machine.handle(Steady(100), Event::Press(PressId(1), transfer.clone()));
        assert_eq!(calls(&sent), [transfer]);
        let Effect::Call { id, .. } = &sent[0] else { panic!("{sent:?}") };
        let mut then = calls(&machine.handle(Steady(110), Event::Press(PressId(1), Press::PlayHere)));
        let answer = serde_json::json!({ "outcome": "sent", "target": { "deviceId": "phone" } });
        let answer = Ok(serde_json::from_value(answer).unwrap());
        then.extend(calls(&machine.handle(Steady(120), Event::Answer { id: id.clone(), answer })));
        assert_eq!(then, [Press::PlayHere]);
    }

    fn answer_here(lease: &str) -> Result<CommandAnswer, lane::Failure> {
        let json = serde_json::json!({ "outcome": "play_here",
            "lease": { "leaseId": lease, "deviceId": "me", "grantedAt": "2026-12-22T05:00:00Z", "renewMs": 30_000 },
            "queue": { "id": "q_1", "items": ["x"], "currentIndex": 0, "positionMs": 7_000, "positionMsAt": 7_000,
                "version": 5, "state": "playing" } });
        Ok(serde_json::from_value(json).unwrap())
    }

    /// The live view with music on the phone.
    fn elsewhere() -> Machine {
        let mut machine = with_queue(false);
        let view = serde_json::json!({ "queue": { "id": "q_1", "items": ["x"], "currentIndex": 0, "positionMs": 0,
            "positionMsAt": 0, "version": 2, "state": "playing",
            "lease": { "deviceId": "phone", "deviceName": "Pixel", "renewMs": 30_000 } } });
        let live = Frame::Live(Box::new(serde_json::from_value(view).unwrap()));
        machine.handle(Steady(1), Event::Frame { id: 3, frame: live });
        machine
    }

    fn is_silenced(effects: &[Effect]) -> bool {
        [Sound::Stop, Sound::FadeOut].map(Effect::Sound).iter().any(|silent| effects.contains(silent))
    }

    #[test]
    fn pause_here_pauses_what_plays_here_and_never_another_device() {
        let mut machine = playing();
        let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::PauseHere));
        assert!(is_silenced(&effects) && calls(&effects).is_empty(), "{effects:?}");
        let (call, write) = write(&effects).unwrap();
        assert!(matches!(write.body, holder::Body::Paused(Some(_))), "{write:?}");
        // The phone took over just before. After the ordinary Pause it would have to be silent too.
        let effects = machine.handle(Steady(200), Event::Written { call, answer: Err(WriteFailure::Lost) });
        assert_eq!(calls(&effects), []);
        // A sound output that is lost now takes the song along that the player keeps open (REQ-SND-10).
        let effects = machine.handle(Steady(300), Event::Press(PressId(1), Press::PauseHere));
        assert!(effects.contains(&Effect::Sound(Sound::Stop)), "{effects:?}");
    }

    /// Segno sends the picked song back, because it does not know of the pause before it. It is sent again, and Segno's
    /// answer to that would be followed by Play.
    #[test]
    fn a_pause_still_holds_for_a_press_that_segno_sends_back() {
        for (pause, sent_again, plays) in
            [(None, 1, true), (Some(Press::PauseHere), 1, false), (Some(Press::Pause), 0, false)]
        {
            let mut machine = playing();
            let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::PauseHere));
            let (call, _) = write(&effects).unwrap();
            // It no longer waits for the pause.
            machine
                .handle(Steady(110), Event::Press(PressId(1), Press::Jump { index: 1, song_id: "y".into() }));
            let effects = machine.handle(Steady(2_200), Event::Time);
            let Some(id) = call_id(&effects) else { panic!("{effects:?}") };
            if let Some(pause) = pause.clone() {
                machine.handle(Steady(2_210), Event::Press(PressId(1), pause));
            }
            let command = serde_json::json!({ "commandId": id, "queueId": "q_1", "action": "jump", "args": { "index": 1 } });
            let command = Box::new(serde_json::from_value(command).unwrap());
            machine
                .handle(Steady(2_220), Event::Frame { id: 9, frame: Frame::Command { command, sent: None } });
            let sent = Ok(serde_json::from_value(serde_json::json!({ "outcome": "sent" })).unwrap());
            machine.handle(Steady(2_230), Event::Answer { id, answer: sent });
            let effects =
                machine.handle(Steady(2_240), Event::Written { call, answer: written(3, "paused") });
            let jumps = calls(&effects).iter().filter(|press| matches!(press, Press::Jump { .. })).count();
            assert_eq!(jumps, sent_again, "{pause:?} {effects:?}");
            let Some(id) = call_id(&effects).filter(|_| jumps > 0) else { continue };
            let silent = serde_json::json!({ "outcome": "applied", "queue": { "id": "q_1", "items": ["x", "y"],
                "currentIndex": 1, "positionMs": 0, "positionMsAt": 0, "version": 4, "state": "paused" } });
            let effects = machine.handle(
                Steady(2_250),
                Event::Answer { id, answer: Ok(serde_json::from_value(silent).unwrap()) },
            );
            assert_eq!(calls(&effects), [Press::Play]);
            let Some(id) = call_id(&effects) else { panic!("{effects:?}") };
            let effects = machine.handle(Steady(2_260), Event::Answer { id, answer: answer_here("ls_9") });
            let starts = effects.iter().any(|effect| matches!(effect, Effect::ReadQueue { .. }));
            assert_eq!(starts, plays, "{pause:?} {effects:?}");
        }
    }

    fn call_id(effects: &[Effect]) -> Option<String> {
        effects
            .iter()
            .find_map(|effect| if let Effect::Call { id, .. } = effect { Some(id.clone()) } else { None })
    }

    /// Headphones that are pulled right after Play, while the phone is still shown as playing.
    #[test]
    fn pause_here_ends_a_start_without_an_answer() {
        let to_me = Press::Transfer { device_id: "me".into() };
        for press in [Press::PlayHere, to_me, Press::Play] {
            let mut machine = elsewhere();
            let effects = machine.handle(Steady(10), Event::Press(PressId(1), press.clone()));
            let Effect::Call { id, .. } = &effects[0] else { panic!("{effects:?}") };
            let paused = machine.handle(Steady(20), Event::Press(PressId(1), Press::PauseHere));
            assert_eq!(calls(&paused), []);
            assert_eq!(machine.facts().moving_to, None);
            // It comes all the same, and is given back.
            let effects =
                machine.handle(Steady(30), Event::Answer { id: id.clone(), answer: answer_here("l") });
            assert!(!effects.iter().any(|effect| matches!(effect, Effect::ReadQueue { .. })), "{press:?}");
            let (_, write) = write(&effects).unwrap();
            assert!(
                matches!(&write.body, holder::Body::Paused(Some(place)) if place.ms == 7_000),
                "{write:?}"
            );
            assert_eq!(calls(&effects), []);
        }
    }

    /// Sent once more it would take the music from the phone.
    #[test]
    fn a_start_only_for_here_is_not_repeated_after_pause_here() {
        for (press, repeats) in [(Press::PlayHere, 0), (Press::Play, 1)] {
            let mut machine = elsewhere();
            let effects = machine.handle(Steady(10), Event::Press(PressId(1), press));
            let Effect::Call { id, .. } = &effects[0] else { panic!("{effects:?}") };
            machine.handle(Steady(20), Event::Press(PressId(1), Press::PauseHere));
            let lost = Event::Answer { id: id.clone(), answer: Err(lane::Failure::NoAnswer) };
            assert_eq!(calls(&machine.handle(Steady(30), lost)).len(), repeats);
        }
    }

    #[test]
    fn pause_here_ends_a_start_that_loads() {
        let mut machine = elsewhere();
        let effects = machine.handle(Steady(10), Event::Press(PressId(1), Press::PlayHere));
        let Effect::Call { id, .. } = &effects[0] else { panic!("{effects:?}") };
        let effects = machine.handle(Steady(30), Event::Answer { id: id.clone(), answer: answer_here("l") });
        assert!(effects.iter().any(|effect| matches!(effect, Effect::ReadQueue { .. })));
        let effects = machine.handle(Steady(40), Event::Press(PressId(1), Press::PauseHere));
        assert!(is_silenced(&effects) && calls(&effects).is_empty(), "{effects:?}");
        assert!(matches!(write(&effects), Some((_, Write { body: holder::Body::Paused(_), .. }))));
    }

    /// Play On from the phone to here. It is refused, so the music goes on there.
    #[test]
    fn pause_here_refuses_a_takeover() {
        let mut machine = elsewhere();
        let command = serde_json::json!({ "commandId": "c_9", "queueId": "q_1", "action": "takeover",
            "lease": { "leaseId": "ls_2", "deviceId": "me", "grantedAt": "2026-12-22T05:00:00Z", "renewMs": 30_000 },
            "playback": { "currentIndex": 0, "positionMs": 5_000 } });
        let command = Box::new(serde_json::from_value(command).unwrap());
        machine.handle(Steady(10), Event::Frame { id: 4, frame: Frame::Command { command, sent: None } });
        let effects = machine.handle(Steady(20), Event::Press(PressId(1), Press::PauseHere));
        let (_, write) = write(&effects).unwrap();
        assert_eq!(write.command, Some(("c_9".into(), Some("cannot_play"))));
        assert_eq!(write.body, holder::Body::Heartbeat { ms: 0 });
        assert_eq!(calls(&effects), []);
    }

    #[test]
    fn pause_here_leaves_the_music_of_another_device_alone() {
        let mut machine = elsewhere();
        let effects = machine.handle(Steady(10), Event::Press(PressId(1), Press::PauseHere));
        // What may still fade out here is all that it ends.
        let only_here = |effect: &Effect| {
            matches!(effect, Effect::WakeAt(_) | Effect::Sound(Sound::Stop) | Effect::Pressed { .. })
        };
        assert!(effects.iter().all(only_here), "{effects:?}");
        // Nor does it stop what was pressed for the phone.
        let effects = machine.handle(Steady(20), Event::Press(PressId(1), Press::Play));
        let Effect::Call { id, .. } = &effects[0] else { panic!("{effects:?}") };
        machine.handle(Steady(30), Event::Press(PressId(1), Press::PauseHere));
        let answer = serde_json::json!({ "outcome": "sent", "target": { "deviceId": "phone" } });
        let answer = Ok(serde_json::from_value(answer).unwrap());
        assert_eq!(calls(&machine.handle(Steady(40), Event::Answer { id: id.clone(), answer })), []);
    }

    /// The last song has ended here, and Segno is about to start the station that follows.
    #[test]
    fn pause_here_refuses_the_station_after_the_end() {
        let from_phone = serde_json::json!({ "deviceId": "phone", "deviceName": "Pixel" });
        let nobody = serde_json::Value::Null;
        // When the pause and the station come, who started it, and whether Play was pressed in between.
        let cases = [
            (Some(100), 300, &nobody, false, true),
            (Some(100), 5_900, &nobody, false, true),
            (Some(100), 7_000, &nobody, false, false),
            (Some(100), 300, &from_phone, false, false),
            (Some(100), 300, &nobody, true, false),
            (None, 300, &nobody, false, false),
        ];
        for (paused, comes, from, plays, refused) in cases {
            let mut machine = with_queue(true);
            let view = serde_json::json!({ "queue": { "id": "q_1", "items": ["x"], "currentIndex": 0, "positionMs": 0,
                "positionMsAt": 0, "version": 2, "state": "stopped", "finished": true },
                "endOfQueue": { "stationId": "liked", "name": "Liked" } });
            let live = Frame::Live(Box::new(serde_json::from_value(view).unwrap()));
            machine.handle(Steady(1), Event::Frame { id: 3, frame: live });
            if let Some(at) = paused {
                assert_eq!(
                    write(&machine.handle(Steady(at), Event::Press(PressId(1), Press::PauseHere))),
                    None
                );
            }
            if plays {
                machine.handle(Steady(200), Event::Press(PressId(1), Press::Play));
            }
            let effects = machine.handle(Steady(comes), station(from));
            let write = write(&effects).map(|(_, write)| write.command.clone());
            assert_eq!(
                write,
                refused.then(|| Some(("c_9".into(), Some("cannot_play")))),
                "{paused:?} {comes}"
            );
            // Only the first one.
            assert_eq!(machine.holder.plays(), !refused);
            let effects = machine.handle(Steady(comes + 10), station(from));
            assert!(self::write(&effects).is_none(), "{effects:?}");
        }
    }

    fn station(from: &serde_json::Value) -> Event {
        let command = serde_json::json!({ "commandId": "c_9", "queueId": "q_dj", "action": "switch", "from": from,
            "lease": { "leaseId": "ls_2", "deviceId": "me", "grantedAt": "2026-12-22T05:00:00Z", "renewMs": 30_000 },
            "args": { "index": 0, "positionMs": 0 } });
        let command = Box::new(serde_json::from_value(command).unwrap());
        Event::Frame { id: 4, frame: Frame::Command { command, sent: None } }
    }

    /// The end is not written yet when the headphones go.
    #[test]
    fn pause_here_refuses_the_station_while_the_end_is_written() {
        let mut machine = playing();
        let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Next));
        let start = effects.iter().find_map(|effect| match effect {
            Effect::Sound(Sound::Load { current, .. }) => Some(current.start),
            _ => None,
        });
        let start = start.unwrap();
        machine.handle(Steady(110), Event::Player(player::Event::Sounding(start)));
        machine.handle(Steady(200), Event::Player(player::Event::Ended(start)));
        assert!(machine.holder.is_finishing());
        machine.handle(Steady(300), Event::Press(PressId(1), Press::PauseHere));
        // Segno answers late. The station follows that answer, not the pause.
        machine.handle(Steady(7_000), Event::Time);
        assert!(machine.holder.is_finishing());
        let effects = machine.handle(Steady(7_100), station(&serde_json::Value::Null));
        let command = effects.iter().find_map(|effect| match effect {
            Effect::Write { write, .. } => write.command.clone(),
            _ => None,
        });
        assert_eq!(command, Some(("c_9".into(), Some("cannot_play"))));
    }

    /// What was pressed waits until Segno knows of the pause before it.
    #[test]
    fn pause_here_also_holds_for_presses_that_wait() {
        let album = Press::Load { what: lane::Load::Album("al_1".into()), index: 0, position_ms: 0 };
        for (press, is_sent) in [(Press::PlayHere, false), (album, true)] {
            let mut machine = playing();
            let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
            let (call, _) = write(&effects).unwrap();
            machine.handle(Steady(110), Event::Press(PressId(1), press.clone()));
            machine.handle(Steady(120), Event::Press(PressId(1), Press::PauseHere));
            let effects = machine.handle(Steady(150), Event::Written { call, answer: written(3, "paused") });
            // The album may be for another device. Only a start here is given back.
            assert_eq!(calls(&effects), if is_sent { vec![press] } else { vec![] });
            let id = effects.iter().find_map(|effect| match effect {
                Effect::Call { id, .. } => Some(id.clone()),
                _ => None,
            });
            let Some(id) = id else { continue };
            let effects = machine.handle(Steady(160), Event::Answer { id, answer: answer_here("ls_9") });
            assert!(matches!(write(&effects), Some((_, Write { body: holder::Body::Paused(_), .. }))));
        }
    }

    /// §7.7: Segno would take it up again at its last song.
    #[test]
    fn there_is_no_seeking_in_a_finished_queue() {
        for press in [Press::Seek { position_ms: 2_000 }, Press::Previous] {
            let mut machine = with_queue(true);
            let effects = machine.handle(Steady(5), Event::Press(PressId(1), press.clone()));
            assert_eq!(calls(&effects), []);
            let effects = with_queue(false).handle(Steady(5), Event::Press(PressId(1), press.clone()));
            assert_eq!(calls(&effects), std::slice::from_ref(&press));
            // The Play before it starts the queue again.
            let effects = machine.handle(Steady(10), Event::Press(PressId(1), Press::Play));
            let Some(Effect::Call { id, .. }) = effects.first() else { panic!("{effects:?}") };
            assert_eq!(calls(&machine.handle(Steady(20), Event::Press(PressId(1), press.clone()))), []);
            let answer = Ok(serde_json::from_value(serde_json::json!({ "outcome": "applied" })).unwrap());
            let effects = machine.handle(Steady(30), Event::Answer { id: id.clone(), answer });
            assert_eq!(calls(&effects), [press]);
        }
    }

    #[test]
    fn next_and_previous_are_offered_where_segno_takes_them() {
        let facts = |index: usize, more: serde_json::Value| {
            let mut queue = queue_json(1, "paused");
            queue["currentIndex"] = index.into();
            queue.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
            let view = serde_json::json!({ "queue": queue, "endOfQueue": { "stationId": "st" } });
            let mut machine = Machine::new(1);
            let frame = Frame::Live(Box::new(serde_json::from_value(view).unwrap()));
            machine.handle(Steady(0), Event::Frame { id: 1, frame });
            let facts = machine.facts();
            (facts.can_go_back, facts.can_go_next)
        };
        assert_eq!(facts(0, serde_json::json!({})), (true, true));
        assert_eq!(facts(1, serde_json::json!({})), (true, false));
        assert_eq!(facts(1, serde_json::json!({ "repeat": "one" })), (true, false));
        assert_eq!(facts(1, serde_json::json!({ "repeat": "all" })), (true, true));
        assert_eq!(facts(1, serde_json::json!({ "station": "st" })), (true, true));
        assert_eq!(facts(0, serde_json::json!({ "finished": true })), (false, false));
        assert_eq!(facts(0, serde_json::json!({ "items": [] })), (false, false));
    }

    /// Lets Segno pass a press on to another device. Gives the machine, the press's id and what that showed.
    fn sent(press: Press) -> (Machine, String, Vec<Effect>) {
        let mut machine = with_queue(false);
        let mut effects = machine.handle(Steady(10), Event::Press(PressId(1), press));
        let Some(Effect::Call { id, .. }) = effects.iter().find(|it| matches!(it, Effect::Call { .. }))
        else {
            panic!("{effects:?}")
        };
        let id = id.clone();
        let answer = Ok(serde_json::from_value(serde_json::json!({ "outcome": "sent" })).unwrap());
        effects.extend(machine.handle(Steady(20), Event::Answer { id: id.clone(), answer }));
        (machine, id, effects)
    }

    fn result(id: &str, result: Result<(), String>) -> Event {
        Event::Frame { id: 3, frame: Frame::Result { command_id: id.into(), result } }
    }

    /// REQ-CON-08: also when a newer press cancelled it, which needs no words.
    #[test]
    fn the_music_is_on_its_way_until_segno_says_how_it_went() {
        for (answer, notices) in [(Ok(()), 0), (Err("superseded"), 0), (Err("no_answer"), 1)] {
            let (mut machine, id, effects) = sent(Press::Transfer { device_id: "phone".into() });
            assert!(effects.contains(&Effect::ShowLive));
            assert_eq!(machine.facts().moving_to.as_deref(), Some("phone"));
            let effects = machine.handle(Steady(30), result(&id, answer.map_err(String::from)));
            assert!(effects.contains(&Effect::ShowLive) && machine.facts().moving_to.is_none());
            assert_eq!(effects.iter().filter(|it| matches!(it, Effect::Notify(_))).count(), notices);
        }
    }

    #[test]
    fn the_music_is_on_its_way_from_the_press_on() {
        let mut machine = playing();
        machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        let effects = machine
            .handle(Steady(110), Event::Press(PressId(1), Press::Transfer { device_id: "phone".into() }));
        assert_eq!(calls(&effects), [], "it waits for the pause");
        assert!(effects.contains(&Effect::ShowLive));
        assert_eq!(machine.facts().moving_to.as_deref(), Some("phone"));
    }

    #[test]
    fn a_seek_elsewhere_shows_its_place_until_segno_does() {
        let place = |machine: &Machine| machine.place().unwrap().position_ms;
        let seek = Press::Seek { position_ms: 60_000 };
        let (mut machine, id, effects) = sent(seek.clone());
        assert!(effects.contains(&Effect::ShowLive));
        machine.handle(Steady(30), result(&id, Ok(())));
        assert_eq!(place(&machine), 60_000, "the view may come later than the result");
        shown_as_player(&mut machine, 40, 4, 2);
        assert_eq!(place(&machine), 0, "the view's own");

        let (mut machine, id, _) = sent(seek.clone());
        let effects = machine.handle(Steady(30), result(&id, Err("cannot_play".into())));
        assert_eq!((place(&machine), effects.contains(&Effect::ShowLive)), (0, true));

        let (mut machine, ..) = sent(seek);
        machine.handle(Steady(10_010), Event::Time);
        assert_eq!(place(&machine), 0, "but not for ever");
    }

    /// Segno's clock runs from the grant on. Shown, it would step back when the sound begins.
    #[test]
    fn the_place_stands_still_until_a_start_sounds() {
        let shown = |machine: &Machine, now| {
            let place = machine.here().map_or_else(|| machine.place().unwrap(), |here| here.place);
            place.position(Steady(now))
        };
        let mut machine = elsewhere();
        let effects = machine.handle(Steady(10), Event::Press(PressId(1), Press::PlayHere));
        let Effect::Call { id, .. } = &effects[0] else { panic!("{effects:?}") };
        assert_eq!(shown(&machine, 510), 509, "the phone plays on");
        let effects = machine.handle(Steady(30), Event::Answer { id: id.clone(), answer: answer_here("l") });
        assert!(effects.contains(&Effect::ShowLive), "{effects:?}");
        let call = effects.iter().find_map(|effect| match effect {
            Effect::ReadQueue { call, .. } => Some(*call),
            _ => None,
        });
        let mine = serde_json::json!({ "queue": { "id": "q_1", "items": ["x"], "currentIndex": 0, "positionMs": 7_000,
            "positionMsAt": 7_020, "version": 5, "state": "playing",
            "lease": { "deviceId": "me", "deviceName": "PC", "renewMs": 30_000 } } });
        let frame = Frame::Live(Box::new(serde_json::from_value(mine.clone()).unwrap()));
        machine.handle(Steady(40), Event::Frame { id: 4, frame });
        assert_eq!((shown(&machine, 40), shown(&machine, 900)), (7_000, 7_000), "while the list is read");
        let mut queue = mine["queue"].clone();
        queue["songs"] = serde_json::json!({ "x": { "id": "x", "durationMs": 200_000 } });
        let queue = serde_json::from_value(queue).unwrap();
        let effects = machine.handle(Steady(50), Event::QueueRead { call: call.unwrap(), answer: Ok(queue) });
        let start = effects.iter().find_map(|effect| match effect {
            Effect::Sound(Sound::Load { current, .. }) => Some(current.start),
            _ => None,
        });
        assert_eq!((shown(&machine, 50), shown(&machine, 900)), (7_000, 7_000), "while the song loads");
        machine.handle(Steady(900), Event::Player(crate::player::Event::Sounding(start.unwrap())));
        assert_eq!((shown(&machine, 900), shown(&machine, 1_000)), (7_000, 7_100));
    }

    /// Play On from the phone to here: it is still heard there.
    #[test]
    fn the_place_runs_on_while_the_other_device_plays_on() {
        let mut machine = elsewhere();
        let command = serde_json::json!({ "commandId": "c_9", "queueId": "q_1", "action": "takeover",
            "lease": { "leaseId": "ls_2", "deviceId": "me", "grantedAt": "2026-12-22T05:00:00Z", "renewMs": 30_000 },
            "playback": { "currentIndex": 0, "positionMs": 5_000 } });
        let command = Box::new(serde_json::from_value(command).unwrap());
        machine.handle(Steady(10), Event::Frame { id: 4, frame: Frame::Command { command, sent: None } });
        assert!(machine.place().unwrap().running);
    }

    #[test]
    fn a_dislike_is_confirmed() {
        let press = Press::Dislike { album_id: Some("al_1".into()) };
        let (.., effects) = sent(press);
        assert!(effects.contains(&Effect::Notify(Notice::Disliked { album_id: "al_1".into() })));
    }

    /// The answer to the Pause may be faster than the push event about it.
    #[test]
    fn a_pause_does_not_show_the_old_view_again() {
        let mut machine = playing();
        shown_as_player(&mut machine, 60, 3, 2);
        let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        let (call, _) = write(&effects).unwrap();
        machine.handle(Steady(150), Event::Written { call, answer: written(3, "paused") });
        assert!(machine.here().is_none());
        let queue = machine.live().shown().unwrap().queue.as_ref().unwrap();
        assert_eq!((queue.state, queue.version), (crate::api::QueueState::Paused, 3));
        assert!(!machine.place().unwrap().running);
    }

    /// REQ-PLY-10: the timer comes by itself when the DJ never starts.
    #[test]
    fn a_dj_that_never_starts_is_shown_in_the_end() {
        let mut run = Timed { machine: with_queue(true), wake: Some(Steady(0)), shown: Vec::new() };
        for (id, queue, station, end) in
            [(3, "q_1", None, Some(serde_json::json!({ "stationId": "st" }))), (4, "q_2", Some("st"), None)]
        {
            let view = serde_json::json!({ "endOfQueue": end, "queue": { "id": queue, "currentIndex": 0,
                "positionMs": 0, "positionMsAt": 0, "version": 1, "state": "stopped", "finished": station.is_none(),
                "station": station } });
            let live = Frame::Live(Box::new(serde_json::from_value(view).unwrap()));
            run.handle(1_000, Event::Frame { id, frame: live });
        }
        let queue = |run: &Timed| run.machine.live().shown().unwrap().queue.as_ref().unwrap().id.clone();
        run.wait(1_000, 10_900);
        assert_eq!(queue(&run), "q_1");
        run.shown.clear();
        run.wait(10_900, 11_000);
        assert_eq!((queue(&run).as_str(), run.shown.contains(&Effect::ShowLive)), ("q_2", true));
    }

    #[test]
    fn adding_without_a_queue_makes_one_first() {
        let mut machine = with_queue(false);
        let nothing = Frame::Live(Box::new(serde_json::from_str("{}").unwrap()));
        machine.handle(Steady(1), Event::Frame { id: 3, frame: nothing });
        let add = Press::Edit(edit::Edit::Append(edit::Songs::Ids(vec!["so_1".into()])));
        let effects = machine.handle(Steady(5), Event::Press(PressId(1), add.clone()));
        let Effect::Call { id, press: Press::New } = &effects[0] else { panic!("{effects:?}") };
        let answer = serde_json::from_str(r#"{"outcome":"applied"}"#).unwrap();
        let effects = machine.handle(Steady(9), Event::Answer { id: id.clone(), answer: Ok(answer) });
        assert!(matches!(&effects[0], Effect::Call { press, .. } if *press == add), "{effects:?}");
    }

    #[test]
    fn two_quick_adds_without_a_queue_make_one() {
        let mut machine = with_queue(false);
        let nothing = Frame::Live(Box::new(serde_json::from_str("{}").unwrap()));
        machine.handle(Steady(1), Event::Frame { id: 3, frame: nothing });
        let add = |id: &str| Press::Edit(edit::Edit::Append(edit::Songs::Ids(vec![id.into()])));
        let mut effects = machine.handle(Steady(5), Event::Press(PressId(1), add("so_1")));
        effects.extend(machine.handle(Steady(6), Event::Press(PressId(1), add("so_2"))));
        let mut sent = Vec::new();
        while let Some(at) = effects.iter().position(|effect| matches!(effect, Effect::Call { .. })) {
            let Effect::Call { id, press } = effects.remove(at) else { unreachable!() };
            sent.push(press);
            let answer = Ok(serde_json::from_str(r#"{"outcome":"applied"}"#).unwrap());
            effects.extend(machine.handle(Steady(9), Event::Answer { id, answer }));
        }
        assert_eq!(sent, [Press::New, add("so_1"), add("so_2")]);
    }

    fn append(songs: Songs) -> Press {
        Press::Edit(edit::Edit::Append(songs))
    }

    fn ids(ids: &str) -> Songs {
        Songs::Ids(ids.chars().map(String::from).collect())
    }

    fn album() -> Songs {
        Songs::Album("al".into())
    }

    fn asked(effects: &[Effect]) -> Option<ReadId> {
        effects.iter().find_map(|effect| match effect {
            Effect::ReadSongs { read, of } if *of == album() => Some(*read),
            _ => None,
        })
    }

    fn read(read: ReadId, songs: &str) -> Event {
        Event::SongsRead { read, ids: Ok(songs.chars().map(String::from).collect()) }
    }

    fn applied(id: String, queue: serde_json::Value) -> Event {
        let answer = serde_json::json!({ "outcome": "applied", "queue": queue });
        Event::Answer { id, answer: Ok(serde_json::from_value(answer).unwrap()) }
    }

    fn queue_of(event: u64, queue: &str, items: &[String]) -> serde_json::Value {
        serde_json::json!({ "id": queue, "items": items, "currentIndex": 0, "positionMs": 0, "positionMsAt": 0,
            "version": event, "state": "paused" })
    }

    /// The live view with these songs.
    fn view(event: u64, queue: &str, songs: &str) -> Event {
        let items: Vec<_> = songs.chars().map(String::from).collect();
        let json = serde_json::json!({ "queue": queue_of(event, queue, &items) });
        Event::Frame { id: event, frame: Frame::Live(Box::new(serde_json::from_value(json).unwrap())) }
    }

    fn paused(songs: &str) -> Machine {
        let mut machine = with_queue(false);
        machine.handle(Steady(1), view(3, "q_1", songs));
        machine
    }

    /// The songs as Segno has them when it carries out what the machine sends, each answered with the new list.
    fn carried_out(machine: &mut Machine, mut effects: Vec<Effect>, songs: &str) -> String {
        let mut list: Vec<String> = songs.chars().map(String::from).collect();
        let mut event = 100;
        while let Some(at) = effects.iter().position(|effect| matches!(effect, Effect::Call { .. })) {
            let Effect::Call { id, press: Press::Edit(edit) } = effects.remove(at) else { panic!("no edit") };
            let new = match (edit.songs(), &edit) {
                (Some(Songs::Ids(new)), _) => new.clone(),
                (None, edit::Edit::Remove { indices, song_ids }) => {
                    assert_eq!([&list[indices[0]]], song_ids[..].iter().collect::<Vec<_>>()[..]);
                    list.remove(indices[0]);
                    Vec::new()
                }
                _ => panic!("{edit:?}"),
            };
            let place = match &edit {
                edit::Edit::Insert { place, .. } => {
                    assert_eq!(*place, edit::Place::new(&list, place.at), "in {list:?}");
                    place.at
                }
                edit::Edit::PlayNext(_) => 1,
                _ => list.len(),
            };
            list.splice(place..place, new);
            event += 1;
            effects.extend(machine.handle(Steady(20), applied(id, queue_of(event, "q_1", &list))));
            effects.extend(machine.handle(Steady(21), view(event, "q_1", &list.concat())));
        }
        list.concat()
    }

    /// REQ-CON-13.
    #[test]
    fn a_song_waits_for_the_slow_album_before_it() {
        let drop = |at: usize| {
            move |songs| {
                let place = edit::Place::new(&["A".into(), "B".into()], at);
                Press::Edit(edit::Edit::Insert { songs, place })
            }
        };
        let next = |songs| Press::Edit(edit::Edit::PlayNext(songs));
        type Way = Box<dyn Fn(Songs) -> Press>;
        let ways: [(Way, &str); 4] = [
            (Box::new(append), "ABabx"),
            (Box::new(drop(1)), "AabxB"),
            (Box::new(drop(2)), "ABabx"),
            // Each goes right after the current song.
            (Box::new(next), "AxabB"),
        ];
        for (way, expected) in ways {
            let mut machine = paused("AB");
            let effects = machine.handle(Steady(5), Event::Press(PressId(1), way(album())));
            assert_eq!(calls(&effects), []);
            let asked = asked(&effects).unwrap();
            assert_eq!(calls(&machine.handle(Steady(6), Event::Press(PressId(1), way(ids("x"))))), []);
            // Play does not wait.
            let effects = machine.handle(Steady(7), Event::Press(PressId(1), Press::Play));
            assert_eq!(calls(&effects), [Press::Play]);
            let Some(Effect::Call { id, .. }) =
                effects.into_iter().find(|it| matches!(it, Effect::Call { .. }))
            else {
                unreachable!()
            };
            let answer = serde_json::from_str(r#"{"outcome":"applied"}"#).unwrap();
            machine.handle(Steady(8), Event::Answer { id, answer: Ok(answer) });
            let effects = machine.handle(Steady(9), read(asked, "ab"));
            assert_eq!(carried_out(&mut machine, effects, "AB"), expected);
        }
    }

    /// Somebody else changed the queue while the album was read.
    #[test]
    fn a_drop_finds_its_place_in_the_list_of_later() {
        let drop = |at| {
            let place = edit::Place::new(&["A".into(), "B".into()], at);
            Event::Press(PressId(1), Press::Edit(edit::Edit::Insert { songs: album(), place }))
        };
        for (at, now, expected) in
            [(1, "CABD", "CAabBD"), (2, "ABD", "ABDab"), (2, "A", "Aab"), (1, "CD", "CD")]
        {
            let mut machine = paused("AB");
            let asked = asked(&machine.handle(Steady(5), drop(at))).unwrap();
            machine.handle(Steady(6), view(50, "q_1", now));
            let effects = machine.handle(Steady(7), read(asked, "ab"));
            let is_lost = effects.contains(&Effect::Notify(Notice::QueueChanged));
            assert_eq!(carried_out(&mut machine, effects, now), expected);
            assert_eq!(is_lost, now == expected, "{now}");
        }
    }

    /// A removal does not wait for the album, whose answer may come before the one to the removal.
    #[test]
    fn a_removal_goes_out_while_an_album_is_read() {
        let place = edit::Place::new(&["A".into(), "B".into()], 1);
        let mut machine = paused("AB");
        let insert = Press::Edit(edit::Edit::Insert { songs: album(), place });
        let asked = asked(&machine.handle(Steady(5), Event::Press(PressId(1), insert))).unwrap();
        let remove = Press::Edit(edit::Edit::Remove { indices: vec![0], song_ids: vec!["A".into()] });
        let mut effects = machine.handle(Steady(6), Event::Press(PressId(1), remove.clone()));
        assert_eq!(calls(&effects), [remove]);
        effects.extend(machine.handle(Steady(7), read(asked, "ab")));
        assert_eq!(carried_out(&mut machine, effects, "AB"), "abB");
    }

    #[test]
    fn an_album_that_cannot_be_read_is_said_and_the_next_song_goes_on() {
        let mut machine = paused("AB");
        let read = asked(&machine.handle(Steady(5), Event::Press(PressId(1), append(album())))).unwrap();
        machine.handle(Steady(6), Event::Press(PressId(1), append(ids("x"))));
        let effects = machine.handle(Steady(7), Event::SongsRead { read, ids: Err(AddFailure::Gone) });
        assert!(effects.contains(&Effect::Notify(Notice::NotAdded(AddFailure::Gone))));
        assert_eq!(calls(&effects), [append(ids("x"))]);
    }

    /// Nothing appears later that the user no longer expects.
    #[test]
    fn what_waits_ends_with_what_it_was_meant_for() {
        let switch = |queue: &str| {
            Event::Press(PressId(1), Press::Switch { queue_id: queue.into(), index: None, here: false })
        };
        let load = Press::Load { what: lane::Load::Album("other".into()), index: 0, position_ms: 0 };
        let ends = [
            Event::Press(PressId(1), Press::New),
            Event::Press(PressId(1), load),
            switch("q_2"),
            Event::LetGo,
            Event::Slept,
            Event::Unauthorized,
        ];
        for end in ends {
            let mut machine = paused("AB");
            let name = format!("{end:?}");
            let asked = asked(&machine.handle(Steady(5), Event::Press(PressId(1), append(album())))).unwrap();
            machine.handle(Steady(6), Event::Press(PressId(1), append(ids("x"))));
            let mut effects = machine.handle(Steady(7), end);
            effects.extend(machine.handle(Steady(8), read(asked, "ab")));
            let adds = calls(&effects).into_iter().any(|press| matches!(press, Press::Edit(_)));
            assert!(
                !adds && !effects.iter().any(|it| matches!(it, Effect::Notify(_))),
                "{name}: {effects:?}"
            );
        }
        // These are no other queue.
        for goes_on in
            [Event::Press(PressId(1), Press::Pause), Event::Press(PressId(1), Press::Next), switch("q_1")]
        {
            let mut machine = paused("AB");
            let asked = asked(&machine.handle(Steady(5), Event::Press(PressId(1), append(album())))).unwrap();
            machine.handle(Steady(6), goes_on);
            machine.handle(Steady(7), read(asked, "ab"));
            assert!(machine.adding.is_empty() && (machine.lane.is_waiting()));
        }
    }

    /// Another device started another queue: a drop has no place there, Add to Queue goes to the queue that is live.
    #[test]
    fn a_queue_that_another_device_started() {
        let mut machine = paused("AB");
        let place = edit::Place::new(&["A".into(), "B".into()], 1);
        let insert = Press::Edit(edit::Edit::Insert { songs: album(), place });
        let asked = asked(&machine.handle(Steady(5), Event::Press(PressId(1), insert.clone()))).unwrap();
        machine.handle(Steady(5), Event::Press(PressId(1), insert));
        machine.handle(Steady(6), Event::Press(PressId(1), append(album())));
        let effects = machine.handle(Steady(7), view(50, "q_2", "C"));
        let said: Vec<_> = effects.iter().filter(|it| matches!(it, Effect::Notify(_))).collect();
        assert_eq!(said, [&Effect::Notify(Notice::QueueChanged)], "once for all");
        let effects = machine.handle(Steady(8), read(asked, "ab"));
        assert_eq!(calls(&effects), [append(ids("ab"))]);
    }

    #[test]
    fn what_is_dropped_without_a_queue_goes_one_after_the_other() {
        let mut machine = with_queue(false);
        let nothing = Frame::Live(Box::new(serde_json::from_str("{}").unwrap()));
        machine.handle(Steady(1), Event::Frame { id: 3, frame: nothing });
        let drop = |songs| {
            let place = edit::Place::new(&[], 0);
            Event::Press(PressId(1), Press::Edit(edit::Edit::Insert { songs, place }))
        };
        let asked = asked(&machine.handle(Steady(5), drop(album()))).unwrap();
        for song in ["x", "y"] {
            machine.handle(Steady(6), drop(ids(song)));
        }
        let mut effects = machine.handle(Steady(7), read(asked, "ab"));
        let new = effects.iter().position(|effect| matches!(effect, Effect::Call { .. })).unwrap();
        let Effect::Call { id, press: Press::New } = effects.remove(new) else { panic!("{effects:?}") };
        effects.extend(machine.handle(Steady(8), applied(id, queue_of(50, "q_1", &[]))));
        assert_eq!(carried_out(&mut machine, effects, ""), "abxy");
    }

    /// The 10 s count for each, not for all together.
    #[test]
    fn many_albums_take_the_time_they_need() {
        let mut machine = paused("A");
        let reads = |effects: &[Effect]| -> Vec<_> {
            let read = |effect: &Effect| match effect {
                Effect::ReadSongs { read, of: Songs::Album(id) } => Some((*read, id.clone())),
                _ => None,
            };
            effects.iter().filter_map(read).collect()
        };
        let mut open = Vec::new();
        for album in "abcdefghij".chars() {
            let press = append(Songs::Album(album.into()));
            open.extend(reads(&machine.handle(Steady(5), Event::Press(PressId(1), press))));
        }
        let (mut now, mut said, mut sent) = (5, Vec::new(), String::new());
        let mut calls = VecDeque::new();
        while !open.is_empty() || !calls.is_empty() {
            now += 4_000;
            let mut effects = Vec::new();
            if let Some((id, press)) = calls.pop_front() {
                let Press::Edit(edit::Edit::Append(Songs::Ids(ids))) = press else { panic!("{press:?}") };
                sent += &ids.concat();
                let list: Vec<_> = format!("A{sent}").chars().map(String::from).collect();
                effects.extend(machine.handle(Steady(now), applied(id, queue_of(now, "q_1", &list))));
            }
            for (id, album) in std::mem::take(&mut open) {
                effects.extend(machine.handle(Steady(now), read(id, &album)));
            }
            effects.extend(machine.handle(Steady(now), Event::Time));
            open.extend(reads(&effects));
            for effect in effects {
                match effect {
                    Effect::Call { id, press } => calls.push_back((id, press)),
                    Effect::Notify(notice) => said.push(notice),
                    _ => {}
                }
            }
        }
        assert_eq!((sent.as_str(), said), ("abcdefghij", vec![]));
    }

    #[test]
    fn an_album_and_a_song_without_a_queue_make_one() {
        let mut machine = with_queue(false);
        let nothing = Frame::Live(Box::new(serde_json::from_str("{}").unwrap()));
        machine.handle(Steady(1), Event::Frame { id: 3, frame: nothing });
        let effects = machine.handle(Steady(5), Event::Press(PressId(1), append(album())));
        assert_eq!(calls(&effects), []);
        machine.handle(Steady(6), Event::Press(PressId(1), append(ids("x"))));
        let mut effects = machine.handle(Steady(7), read(asked(&effects).unwrap(), "ab"));
        let mut sent = Vec::new();
        while let Some(at) = effects.iter().position(|effect| matches!(effect, Effect::Call { .. })) {
            let Effect::Call { id, press } = effects.remove(at) else { unreachable!() };
            sent.push(press);
            let queue = queue_of(100 + sent.len() as u64, "q_9", &[]);
            effects.extend(machine.handle(Steady(9), applied(id, queue)));
        }
        assert_eq!(sent, [Press::New, append(ids("ab")), append(ids("x"))]);
    }

    /// REQ-PLY-13: silent is never shown as playing, also while Segno cannot be told.
    #[test]
    fn a_pause_that_segno_does_not_have_yet_shows_as_paused() {
        let mut machine = playing();
        assert!(machine.here().unwrap().playing);
        let effects = machine.handle(Steady(5_000), Event::Press(PressId(1), Press::Pause));
        let (call, _) = write(&effects).unwrap();
        assert!(effects.contains(&Effect::ShowLive));
        machine.handle(Steady(6_000), Event::Written { call, answer: Err(WriteFailure::NoAnswer) });
        let here = machine.here().unwrap();
        assert!(!here.playing);
        assert_eq!(here.place.position(Steady(60_000)), here.place.position(Steady(6_000)));

        let effects = machine.handle(Steady(20_000), Event::Time);
        let (call, _) = write(&effects).unwrap();
        let effects = machine.handle(Steady(20_010), Event::Written { call, answer: written(3, "paused") });
        assert!(machine.here().is_none() && effects.contains(&Effect::ShowLive), "{effects:?}");
    }

    /// Segno writes down where it grants a queue, also one that played elsewhere, and its clock runs from there.
    #[test]
    fn nothing_is_left_out_at_the_start() {
        for from in [0, 60_000] {
            let mut machine = with_queue(false);
            let effects = machine.handle(Steady(10), Event::Press(PressId(1), Press::Play));
            let [Effect::Call { id, .. }, ..] = &effects[..] else { panic!("{effects:?}") };
            let mut queue = queue_json(1, "playing");
            (queue["positionMs"], queue["positionMsAt"]) = (from.into(), (from + 6).into());
            let lease = serde_json::json!({ "leaseId": "ls_1", "deviceId": "me", "renewMs": 30000 });
            let answer = serde_json::json!({ "outcome": "play_here", "lease": lease, "queue": queue });
            let answer = Ok(serde_json::from_value(answer).unwrap());
            let effects = machine.handle(Steady(20), Event::Answer { id: id.clone(), answer });
            let Some(Effect::ReadQueue { call, .. }) = effects.first() else { panic!("{effects:?}") };
            queue["positionMsAt"] = (from + 40).into();
            queue["songs"] =
                serde_json::json!({ "a": { "id": "a", "durationMs": 200_000 }, "b": { "id": "b" } });
            let answer = Ok(serde_json::from_value(queue).unwrap());
            let effects = machine.handle(Steady(60), Event::QueueRead { call: *call, answer });
            let at = effects.iter().find_map(|effect| match effect {
                Effect::Sound(Sound::Load { at_ms, .. }) => Some(*at_ms),
                _ => None,
            });
            assert_eq!(at, Some(from));
        }
    }

    #[test]
    fn wakes_for_whichever_module_comes_first() {
        let mut machine = with_queue(false);
        let effects = machine.handle(Steady(1_000), Event::Press(PressId(1), Press::Next));
        assert_eq!(effects.last(), Some(&Effect::WakeAt(Steady(11_000))));
        let effects = machine.handle(Steady(11_000), Event::Time);
        let failed = Effect::Pressed { id: PressId(1), outcome: Outcome::Failed };
        let expected = [Effect::Notify(Notice::SegnoDidNotAnswer), Effect::WakeAt(Steady(50_000)), failed];
        assert_eq!(effects, expected);
    }
    /// Lets this computer play the queue, as version 2 of it.
    fn playing() -> Machine {
        playing_of(queue_json(1, "paused"))
    }

    /// The first song of this queue plays here, and Segno has confirmed that as version 2.
    fn playing_of(mut queue: serde_json::Value) -> Machine {
        let mut machine = with_queue(false);
        let effects = machine.handle(Steady(10), Event::Press(PressId(1), Press::Play));
        let [Effect::Call { id, .. }, ..] = &effects[..] else { panic!("{effects:?}") };
        let lease = serde_json::json!({ "leaseId": "ls_1", "deviceId": "me", "renewMs": 30000 });
        let answer = serde_json::json!({ "outcome": "play_here", "lease": lease, "queue": queue });
        let answer = Ok(serde_json::from_value(answer).unwrap());
        let effects = machine.handle(Steady(20), Event::Answer { id: id.clone(), answer });
        let Some(Effect::ReadQueue { call, .. }) = effects.first() else { panic!("{effects:?}") };
        queue["songs"] = serde_json::json!({ "a": { "id": "a", "durationMs": 200_000 }, "b": { "id": "b" } });
        let answer = Ok(serde_json::from_value(queue.clone()).unwrap());
        let effects = machine.handle(Steady(30), Event::QueueRead { call: *call, answer });
        let load = effects.iter().find_map(|effect| match effect {
            Effect::Sound(Sound::Load { current, .. }) => Some(current.start),
            _ => None,
        });
        let effects = machine.handle(Steady(40), Event::Player(player::Event::Sounding(load.unwrap())));
        let (call, _) = write(&effects).unwrap();
        queue.as_object_mut().unwrap().remove("songs");
        (queue["version"], queue["state"]) = (2.into(), "playing".into());
        let answer = Ok(serde_json::from_value(queue).unwrap());
        machine.handle(Steady(50), Event::Written { call, answer });
        machine
    }

    /// `q_1` with these songs, held here.
    fn held(version: u64, index: usize, songs: &str) -> serde_json::Value {
        let mut queue = queue_json(version, "playing");
        queue["items"] = songs.chars().map(String::from).collect();
        queue["currentIndex"] = index.into();
        queue["lease"] = serde_json::json!({ "leaseId": "ls_1", "deviceId": "me", "renewMs": 30000 });
        queue
    }

    /// The row that is marked after this view.
    fn row_in(machine: &mut Machine, now: u64, queue: serde_json::Value) -> Option<usize> {
        let live = serde_json::from_value(serde_json::json!({ "queue": queue })).unwrap();
        machine.handle(Steady(now), Event::Frame { id: now, frame: Frame::Live(Box::new(live)) });
        machine.here().unwrap().index
    }

    /// REQ-CON-01: the holder reads the new list only after it is shown.
    #[test]
    fn the_row_is_of_the_list_that_is_shown() {
        let mut machine = playing();
        assert_eq!(row_in(&mut machine, 100, held(3, 2, "xyab")), Some(2));
        assert!(machine.facts().can_go_next);
        // The song is taken out, and it plays on until the holder has read the list.
        assert_eq!(row_in(&mut machine, 200, held(4, 0, "xy")), None);
        assert_eq!(machine.here().unwrap().song_id, "a");
        assert_eq!(row_in(&mut machine, 300, held(5, 1, "xa")), Some(1));
        assert!(!machine.facts().can_go_next);
    }

    #[test]
    fn a_song_twice_in_a_row_is_marked_where_it_plays() {
        let mut queue = queue_json(1, "paused");
        queue["items"] = serde_json::json!(["a", "a", "b"]);
        let mut machine = playing_of(queue);
        assert_eq!(row_in(&mut machine, 100, held(2, 0, "aab")), Some(0));
        let mut effects = machine.handle(Steady(200), Event::Press(PressId(1), Press::Next));
        let start = effects.iter().find_map(|effect| match effect {
            Effect::Sound(Sound::Load { current, .. }) => Some(current.start),
            _ => None,
        });
        assert_eq!(machine.here().unwrap().index, Some(1), "Segno does not know it yet");
        effects.extend(machine.handle(Steady(300), Event::Player(player::Event::Sounding(start.unwrap()))));
        let (call, _) = write(&effects).unwrap_or_else(|| panic!("{effects:?}"));
        let answer = Ok(serde_json::from_value(held(3, 1, "aab")).unwrap());
        machine.handle(Steady(400), Event::Written { call, answer });
        let row = |version, index, songs| {
            let queue = serde_json::from_value(held(version, index, songs)).unwrap();
            machine.holder.here(Some(&queue)).unwrap().index
        };
        assert_eq!(row(2, 0, "aab"), Some(1), "a view from before");
        assert_eq!(row(3, 1, "aab"), Some(1));
        // Segno says which of them it is, also where the other one is nearer.
        assert_eq!(row(4, 3, "xaba"), Some(3));
    }

    #[test]
    fn another_queue_has_no_row_for_what_plays_here() {
        let machine = playing();
        let mut queue = held(9, 0, "ab");
        queue["id"] = "q_2".into();
        let row = |shown: Option<&Queue>| machine.holder.here(shown).unwrap().index;
        assert_eq!((row(serde_json::from_value(queue).ok().as_ref()), row(None)), (None, None));
    }

    /// REQ-PLY-13: Segno still names the song that was there before.
    #[test]
    fn a_pause_is_marked_in_the_list_that_is_shown() {
        let mut machine = playing();
        machine.handle(Steady(5_000), Event::Press(PressId(1), Press::Pause));
        assert_eq!(row_in(&mut machine, 5_100, held(3, 1, "xab")), Some(1));
    }

    fn queue_json(version: u64, state: &str) -> serde_json::Value {
        serde_json::json!({ "id": "q_1", "items": ["a", "b"], "currentIndex": 0, "positionMs": 0, "positionMsAt": 0,
            "version": version, "state": state })
    }

    fn written(version: u64, state: &str) -> Result<Box<Queue>, WriteFailure> {
        Ok(serde_json::from_value(queue_json(version, state)).unwrap())
    }

    fn write(effects: &[Effect]) -> Option<(CallId, &Write)> {
        effects.iter().find_map(|effect| match effect {
            Effect::Write { call, write } => Some((*call, write)),
            _ => None,
        })
    }

    fn calls(effects: &[Effect]) -> Vec<Press> {
        let call = |effect: &Effect| match effect {
            Effect::Call { press, .. } => Some(press.clone()),
            _ => None,
        };
        effects.iter().filter_map(call).collect()
    }

    /// Segno's view with this computer as the player.
    fn shown_as_player(machine: &mut Machine, now: u64, id: u64, version: u64) -> Vec<Effect> {
        let mut queue = queue_json(version, "playing");
        queue["lease"] = serde_json::json!({ "leaseId": null, "deviceId": "me", "renewMs": 30000 });
        let view = serde_json::from_value(serde_json::json!({ "queue": queue })).unwrap();
        machine.handle(Steady(now), Event::Frame { id, frame: Frame::Live(Box::new(view)) })
    }

    /// REQ-PLY-03.
    #[test]
    fn play_waits_until_segno_has_the_pause() {
        let mut machine = playing();
        let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        let (call, _) = write(&effects).unwrap();
        assert_eq!(calls(&effects), []);
        assert_eq!(calls(&machine.handle(Steady(110), Event::Press(PressId(1), Press::Play))), []);
        let mut answered = machine.handle(Steady(150), Event::Written { call, answer: written(3, "paused") });
        assert_eq!(calls(&answered), [Press::Play]);

        let mut machine = playing();
        machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        machine.handle(Steady(110), Event::Press(PressId(1), Press::Play));
        assert_eq!(calls(&machine.handle(Steady(2_109), Event::Time)), []);
        answered = machine.handle(Steady(2_110), Event::Time);
        assert_eq!(calls(&answered), [Press::Play], "but not for ever");
    }

    #[test]
    fn a_pause_takes_back_the_play_that_still_waits() {
        let mut machine = playing();
        machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        machine.handle(Steady(110), Event::Press(PressId(1), Press::Play));
        machine.handle(Steady(120), Event::Press(PressId(1), Press::Pause));
        assert_eq!(calls(&machine.handle(Steady(5_000), Event::Time)), []);
    }

    /// REQ-PLY-02: whatever could start music after the first Pause.
    #[test]
    fn the_last_press_is_pause_and_nothing_starts() {
        let album = Press::Load { what: lane::Load::Album("al_1".into()), index: 0, position_ms: 0 };
        let other = Press::Transfer { device_id: "phone".into() };
        for press in [album, other, Press::Switch { queue_id: "q_2".into(), index: None, here: false }] {
            let mut machine = playing();
            let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
            let (call, _) = write(&effects).unwrap();
            machine.handle(Steady(110), Event::Press(PressId(1), press));
            machine.handle(Steady(120), Event::Press(PressId(1), Press::Pause));
            let effects = machine.handle(Steady(150), Event::Written { call, answer: written(3, "paused") });
            assert_eq!(calls(&effects), []);
            assert_eq!(calls(&machine.handle(Steady(5_000), Event::Time)), []);
        }
    }

    /// REQ-DSK-06.
    #[test]
    fn a_sleep_pauses() {
        let mut machine = playing();
        let effects = machine.handle(Steady(9_000_000), Event::Slept);
        assert!(is_silenced(&effects));
        assert!(matches!(write(&effects), Some((_, Write { body: holder::Body::Paused(_), .. }))));
    }

    #[test]
    fn signed_out_is_silent_and_writes_nothing() {
        let mut machine = playing();
        let effects = machine.handle(Steady(100), Event::Unauthorized);
        assert!(is_silenced(&effects));
        assert_eq!(write(&effects), None);
    }

    /// The answer to a press was lost, and with it the lease.
    #[test]
    fn a_lease_nobody_knows_is_given_back() {
        let mut machine = with_queue(false);
        shown_as_player(&mut machine, 100, 3, 5);
        assert!(
            !machine.handle(Steady(2_099), Event::Time).contains(&Effect::ReadLease),
            "a command may follow"
        );
        assert!(machine.handle(Steady(2_100), Event::Time).contains(&Effect::ReadLease));
        assert!(!machine.handle(Steady(9_000), Event::Time).contains(&Effect::ReadLease), "once");
        let mut queue = queue_json(5, "playing");
        queue["lease"] = serde_json::json!({ "leaseId": "ls_7", "deviceId": "me", "renewMs": 30000 });
        let view = serde_json::from_value(serde_json::json!({ "queue": queue })).unwrap();
        let effects = machine.handle(Steady(9_100), Event::LeaseRead(Some(Box::new(view))));
        let (_, write) = write(&effects).unwrap();
        let place = Some(Place { index: 0, song_id: "a".into(), ms: 0 });
        assert_eq!((write.lease_id.as_str(), &write.body), ("ls_7", &holder::Body::Paused(place)));
    }

    /// Segno sent a press of ours back here, because it did not know of the pause yet.
    #[test]
    fn a_press_that_comes_back_during_a_pause_is_sent_again() {
        let mut machine = playing();
        let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        let (paused, _) = write(&effects).unwrap();
        machine.handle(Steady(110), Event::Press(PressId(1), Press::Next));
        let effects = machine.handle(Steady(2_110), Event::Time);
        let id = effects.iter().find_map(|effect| match effect {
            Effect::Call { id, press: Press::Next } => Some(id.clone()),
            _ => None,
        });
        let back =
            serde_json::json!({ "commandId": id.clone().unwrap(), "queueId": "q_1", "action": "next" });
        let command = Box::new(serde_json::from_value(back).unwrap());
        machine.handle(Steady(2_150), Event::Frame { id: 9, frame: Frame::Command { command, sent: None } });
        let effects =
            machine.handle(Steady(2_300), Event::Written { call: paused, answer: written(3, "paused") });
        assert_eq!(calls(&effects), [Press::Next]);
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, Effect::Call { id: new, .. } if Some(new) == id.as_ref()))
        );
        let failed = Frame::Result { command_id: id.unwrap(), result: Err("no_answer".into()) };
        let effects = machine.handle(Steady(8_000), Event::Frame { id: 10, frame: failed });
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::Notify(_))), "{effects:?}");
    }

    /// Two seeks in a row: Segno's view of the first one is older than what was asked for last.
    #[test]
    fn the_first_of_two_seeks_does_not_move_the_place_back() {
        let shown = |machine: &mut Machine, now: u64, id: u64, version: u64, ms: u64| {
            let mut queue = queue_json(version, "playing");
            (queue["positionMs"], queue["positionMsAt"]) = (ms.into(), ms.into());
            queue["lease"] = serde_json::json!({ "leaseId": null, "deviceId": "phone", "renewMs": 30000 });
            let view = serde_json::from_value(serde_json::json!({ "queue": queue })).unwrap();
            machine.handle(Steady(now), Event::Frame { id, frame: Frame::Live(Box::new(view)) });
        };
        let place = |machine: &Machine| machine.place().unwrap().position_ms;
        let (mut machine, first, _) = sent(Press::Seek { position_ms: 60_000 });
        let effects =
            machine.handle(Steady(150), Event::Press(PressId(1), Press::Seek { position_ms: 90_000 }));
        let Some(Effect::Call { id: second, .. }) =
            effects.iter().find(|it| matches!(it, Effect::Call { .. }))
        else {
            panic!("{effects:?}")
        };
        shown(&mut machine, 200, 4, 2, 60_000);
        machine.handle(Steady(201), result(&first, Ok(())));
        assert_eq!(place(&machine), 90_000);
        let answer = Ok(serde_json::from_value(serde_json::json!({ "outcome": "sent" })).unwrap());
        machine.handle(Steady(210), Event::Answer { id: second.clone(), answer });
        shown(&mut machine, 350, 5, 3, 90_000);
        machine.handle(Steady(351), result(second, Ok(())));
        shown(&mut machine, 400, 6, 3, 90_050);
        assert_eq!(place(&machine), 90_050, "Segno's own again");
    }

    /// Another device took over just before Pause. What was pressed after the pause is the newer wish.
    #[test]
    fn a_pause_that_was_overtaken_does_not_undo_the_press_after_it() {
        let switch = Press::Switch { queue_id: "q_2".into(), index: None, here: false };
        let transfer = Press::Transfer { device_id: "phone".into() };
        for press in [Press::Play, switch, transfer] {
            for late in [false, true] {
                let mut machine = playing();
                let effects = machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
                let (call, _) = write(&effects).unwrap();
                let mut sent = calls(&machine.handle(Steady(300), Event::Press(PressId(1), press.clone())));
                let mut now = 310;
                if late {
                    let effects = machine.handle(Steady(2_300), Event::Time);
                    sent.extend(calls(&effects));
                    let Some(Effect::Call { id, .. }) =
                        effects.iter().find(|effect| matches!(effect, Effect::Call { .. }))
                    else {
                        panic!("{effects:?}")
                    };
                    let answer = serde_json::json!({ "outcome": "applied" });
                    let answer = Ok(serde_json::from_value(answer).unwrap());
                    machine.handle(Steady(2_350), Event::Answer { id: id.clone(), answer });
                    now = 2_400;
                }
                let lost = Err(WriteFailure::Lost);
                let mut effects = machine.handle(Steady(now), Event::Written { call, answer: lost });
                for step in 0..6 {
                    let call = effects.iter().find_map(|effect| match effect {
                        Effect::Call { id, press } => Some((id.clone(), press.clone())),
                        _ => None,
                    });
                    sent.extend(calls(&effects));
                    let event = call.map_or(Event::Time, |(id, _)| {
                        let answer = serde_json::json!({ "outcome": "applied" });
                        Event::Answer { id, answer: Ok(serde_json::from_value(answer).unwrap()) }
                    });
                    effects = machine.handle(Steady(now + 10 * (step + 1)), event);
                }
                assert_eq!(sent.last(), Some(&press), "late: {late}, all: {sent:?}");
            }
        }
    }

    /// Another queue is live before the edit could go out, and may have the same song at the same place. Segno would take
    /// the edit: it names no queue.
    #[test]
    fn an_edit_that_waited_is_not_sent_for_another_queue() {
        let remove = || Press::Edit(edit::Edit::Remove { indices: vec![1], song_ids: vec!["b".into()] });
        let mut other = queue_json(9, "paused");
        other["id"] = "q_other".into();
        let view = serde_json::json!({ "queue": other });
        let frame = || Frame::Live(Box::new(serde_json::from_value(view.clone()).unwrap()));
        let changed = Effect::Notify(Notice::QueueChanged);

        // It waited for the answer to the press before it.
        let mut machine = with_queue(false);
        assert_eq!(
            calls(&machine.handle(Steady(10), Event::Press(PressId(1), Press::SkipAlbum))),
            [Press::SkipAlbum]
        );
        assert_eq!(calls(&machine.handle(Steady(20), Event::Press(PressId(1), remove()))), []);
        let effects = machine.handle(Steady(30), Event::Frame { id: 50, frame: frame() });
        assert!(effects.contains(&changed), "{effects:?}");
        assert_eq!(calls(&machine.handle(Steady(3_000), Event::Time)), []);

        // It waited for a write of this computer.
        let mut machine = playing();
        machine.handle(Steady(100), Event::Press(PressId(1), Press::Pause));
        assert_eq!(calls(&machine.handle(Steady(110), Event::Press(PressId(1), remove()))), []);
        let mut effects = machine.handle(Steady(120), Event::Frame { id: 50, frame: frame() });
        effects.extend(machine.handle(Steady(3_000), Event::Time));
        assert!(effects.contains(&changed) && !calls(&effects).contains(&remove()), "{effects:?}");
    }

    // ---- What becomes of a press (REQ-CON-14)

    use lane::{AddFailure, Outcome::*};

    fn outcomes(effects: &[Effect]) -> Vec<(u64, Outcome)> {
        let outcome = |effect: &Effect| match effect {
            Effect::Pressed { id, outcome } => Some((id.0, *outcome)),
            _ => None,
        };
        effects.iter().filter_map(outcome).collect()
    }

    fn open(machine: &Machine) -> Vec<u64> {
        machine.presses().map(|id| id.0).collect()
    }

    /// Presses it, and gives the id of its call.
    fn called(machine: &mut Machine, now: u64, id: u64, press: Press) -> String {
        let effects = machine.handle(Steady(now), Event::Press(PressId(id), press));
        assert_eq!(outcomes(&effects), []);
        call_id(&effects).unwrap()
    }

    fn sent_on(id: &str) -> Event {
        let answer =
            serde_json::json!({ "outcome": "sent", "target": { "deviceId": "p", "deviceName": "P" } });
        Event::Answer { id: id.into(), answer: Ok(serde_json::from_value(answer).unwrap()) }
    }

    fn songs(songs: &str) -> Vec<String> {
        songs.chars().map(String::from).collect()
    }

    fn hello(event: u64) -> Event {
        let frame = Frame::Hello { heartbeat_ms: 25_000, device_id: "me".into() };
        Event::Frame { id: event, frame }
    }

    #[test]
    fn a_press_is_done_when_the_view_shows_it() {
        let load = Press::Load { what: lane::Load::Album("al".into()), index: 0, position_ms: 0 };
        for (press, queue) in
            [(append(ids("x")), "q_1"), (Press::SkipAlbum, "q_1"), (Press::New, "q_2"), (load, "q_2")]
        {
            let mut machine = paused("ab");
            let call = called(&mut machine, 10, 7, press);
            let effects = machine.handle(Steady(20), applied(call, queue_of(5, queue, &songs("abx"))));
            assert_eq!(outcomes(&effects), [], "the view still shows the queue from before");
            assert_eq!(open(&machine), [7]);
            let effects = machine.handle(Steady(25), view(4, "q_1", "ab"));
            assert_eq!(outcomes(&effects), [], "nor does this one show it");
            let effects = machine.handle(Steady(30), view(5, queue, "abx"));
            assert_eq!(outcomes(&effects), [(7, Done)]);
            let shown = effects.iter().position(|effect| *effect == Effect::ShowLive).unwrap();
            assert!(shown < effects.len() - 1, "{effects:?}");
            assert_eq!(open(&machine), [0; 0]);
        }
    }

    #[test]
    fn a_press_is_done_at_once_when_the_view_was_faster() {
        let mut machine = paused("ab");
        let call = called(&mut machine, 10, 7, append(ids("x")));
        machine.handle(Steady(15), view(5, "q_1", "abx"));
        let effects = machine.handle(Steady(20), applied(call, queue_of(5, "q_1", &songs("abx"))));
        assert_eq!(outcomes(&effects), [(7, Done)]);
    }

    #[test]
    fn the_first_view_of_a_connection_can_be_older_than_the_answer() {
        let mut machine = paused("ab");
        let call = called(&mut machine, 10, 7, append(ids("x")));
        machine.handle(Steady(20), applied(call, queue_of(5, "q_1", &songs("abx"))));
        machine.handle(Steady(30), hello(20));
        let mut older = view(4, "q_1", "ab");
        if let Event::Frame { id, .. } = &mut older {
            *id = 21;
        }
        assert_eq!(outcomes(&machine.handle(Steady(40), older)), []);
        assert_eq!(outcomes(&machine.handle(Steady(50), view(22, "q_1", "abx"))), [(7, Done)]);
    }

    #[test]
    fn a_view_that_does_not_come_is_not_waited_for_longer_than_10_s() {
        let mut machine = paused("ab");
        let call = called(&mut machine, 10, 7, append(ids("x")));
        machine.handle(Steady(20), applied(call, queue_of(5, "q_1", &songs("abx"))));
        assert_eq!(outcomes(&machine.handle(Steady(10_019), Event::Time)), []);
        let effects = machine.handle(Steady(10_020), Event::Time);
        assert_eq!(outcomes(&effects), [(7, Done)]);
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::Notify(_))));

        let mut machine = Timed { machine: paused("ab"), wake: None, shown: Vec::new() };
        let call = called(&mut machine.machine, 10, 7, append(ids("x")));
        machine.handle(20, applied(call, queue_of(5, "q_1", &songs("abx"))));
        machine.wait(20, 10_020);
        assert_eq!(outcomes(&machine.shown), [(7, Done)], "it asks to be woken for that");
    }

    /// Segno sends the view of the change before the result (§7.9.9).
    #[test]
    fn a_press_for_another_device_is_done_with_its_result() {
        let results = [
            (Ok(()), Done, 0),
            (Err("superseded"), GivenUp, 0),
            (Err("no_answer"), Failed, 1),
            (Err("song_unavailable"), Failed, 1),
        ];
        for (answer, outcome, notices) in results {
            let mut machine = elsewhere();
            let call = called(&mut machine, 10, 7, Press::Next);
            assert_eq!(outcomes(&machine.handle(Steady(20), sent_on(&call))), []);
            let effects = machine.handle(Steady(30), result(&call, answer.map_err(String::from)));
            assert_eq!(outcomes(&effects), [(7, outcome)]);
            let told = effects.iter().filter(|effect| matches!(effect, Effect::Notify(_))).count();
            assert_eq!(told, notices);
        }
    }

    #[test]
    fn a_result_before_the_first_view_waits_for_it() {
        let mut machine = elsewhere();
        let call = called(&mut machine, 10, 7, Press::Next);
        machine.handle(Steady(20), sent_on(&call));
        machine.handle(Steady(30), hello(20));
        assert_eq!(outcomes(&machine.handle(Steady(31), result(&call, Ok(())))), []);
        assert_eq!(outcomes(&machine.handle(Steady(32), view(21, "q_1", "x"))), [(7, Done)]);
    }

    #[test]
    fn a_press_that_is_not_carried_out_has_failed() {
        let changed =
            |list: &str| Err(Failure::Changed(QueueList { queue_id: "q_1".into(), items: songs(list) }));
        let remove = Press::Edit(edit::Edit::Remove { indices: vec![1], song_ids: songs("b") });
        let refused = || Err(Failure::Refused(crate::http::Code::EndOfQueue));
        for (press, answer) in [(Press::Next, refused()), (remove.clone(), changed("a"))] {
            let mut machine = paused("ab");
            let id = called(&mut machine, 10, 7, press);
            let effects = machine.handle(Steady(20), Event::Answer { id, answer });
            assert!(effects.iter().any(|effect| matches!(effect, Effect::Notify(_))));
            assert_eq!(outcomes(&effects), [(7, Failed)]);
        }
        // An edit that is sent again for the new list is still the same press.
        let mut machine = paused("ab");
        let id = called(&mut machine, 10, 7, remove);
        let effects = machine.handle(Steady(20), Event::Answer { id, answer: changed("xab") });
        assert_eq!((outcomes(&effects), open(&machine)), (vec![], vec![7]));
        // As is the Play that follows a jump in a paused queue.
        let mut machine = paused("ab");
        let id = called(&mut machine, 10, 7, Press::Jump { index: 1, song_id: "b".into() });
        let effects = machine.handle(Steady(20), applied(id, queue_of(5, "q_1", &songs("ab"))));
        assert_eq!((calls(&effects), outcomes(&effects)), (vec![Press::Play], vec![]));
        assert_eq!(open(&machine), [7]);
    }

    #[test]
    fn an_album_that_cannot_be_read_has_failed() {
        let mut machine = paused("ab");
        let asked = asked(&machine.handle(Steady(5), Event::Press(PressId(7), append(album())))).unwrap();
        machine.handle(Steady(6), Event::Press(PressId(8), append(ids("x"))));
        let failed = Event::SongsRead { read: asked, ids: Err(AddFailure::NoAnswer) };
        let effects = machine.handle(Steady(7), failed);
        assert_eq!((outcomes(&effects), open(&machine)), (vec![(7, Failed)], vec![8]));
    }

    /// One press in every place where it can wait: for the songs of an album, for its turn, for Segno's answer, for
    /// another device and for the view.
    fn everywhere() -> Machine {
        let mut machine = paused("ab");
        let call = called(&mut machine, 10, 1, Press::Shuffle(true));
        machine.handle(Steady(11), applied(call, queue_of(9, "q_1", &songs("ab"))));
        let call = called(&mut machine, 20, 2, Press::Next);
        machine.handle(Steady(21), sent_on(&call));
        called(&mut machine, 30, 3, Press::Previous);
        for (id, press) in [(4, Press::Next), (5, append(album())), (6, append(ids("x")))] {
            machine.handle(Steady(31), Event::Press(PressId(id), press));
        }
        let mut waiting = open(&machine);
        waiting.sort_unstable();
        assert_eq!(waiting, [1, 2, 3, 4, 5, 6]);
        machine
    }

    #[test]
    fn a_sign_out_ends_every_press() {
        let mut machine = everywhere();
        let effects = machine.handle(Steady(40), Event::Unauthorized);
        let mut ended = outcomes(&effects);
        ended.sort_unstable_by_key(|(id, _)| *id);
        assert_eq!(ended, [1, 2, 3, 4, 5, 6].map(|id| (id, GivenUp)));
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::Notify(_))));
        assert_eq!(open(&machine), [0; 0]);
        let effects = machine.handle(Steady(20_000), Event::Time);
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::Notify(_))), "{effects:?}");
    }

    #[test]
    fn a_sleep_ends_what_waits() {
        let mut ended = outcomes(&everywhere().handle(Steady(60_000), Event::Slept));
        ended.sort_unstable_by_key(|(id, _)| *id);
        // The first one was carried out, and its 10 s are over.
        assert_eq!(ended, [(1, Done), (2, GivenUp), (3, GivenUp), (4, GivenUp), (5, GivenUp), (6, GivenUp)]);
        let mut machine = everywhere();
        let mut ended = outcomes(&machine.handle(Steady(40), Event::Slept));
        ended.sort_unstable_by_key(|(id, _)| *id);
        assert_eq!(
            ended,
            [(4, GivenUp), (5, GivenUp), (6, GivenUp)],
            "after a short one the rest is answered"
        );
    }

    #[test]
    fn another_queue_ends_what_was_still_to_be_added() {
        let mut machine = paused("ab");
        machine.handle(Steady(5), Event::Press(PressId(1), append(album())));
        let effects = machine.handle(Steady(6), Event::Press(PressId(2), Press::New));
        assert_eq!(outcomes(&effects), [(1, GivenUp)]);
    }

    #[test]
    fn a_start_here_is_done_with_its_view_or_ends_before() {
        let pause = Event::Press(PressId(8), Press::PauseHere);
        let mut machine = with_queue(false);
        let id = called(&mut machine, 10, 7, Press::Play);
        assert_eq!(
            outcomes(&machine.handle(Steady(20), Event::Answer { id, answer: answer_here("ls_1") })),
            []
        );
        let mut paused = outcomes(&machine.handle(Steady(30), pause));
        paused.sort_unstable_by_key(|(id, _)| *id);
        assert_eq!(paused, [(7, GivenUp), (8, Done)]);

        let mut machine = with_queue(false);
        let id = called(&mut machine, 10, 7, Press::Play);
        machine.handle(Steady(20), Event::Answer { id, answer: answer_here("ls_1") });
        assert_eq!(outcomes(&shown_as_player(&mut machine, 30, 9, 4)), [], "from before");
        assert_eq!(outcomes(&shown_as_player(&mut machine, 40, 10, 5)), [(7, Done)]);

        // Its queue cannot be read any more, which a notice says.
        let mut machine = with_queue(false);
        let id = called(&mut machine, 10, 7, Press::Play);
        let effects = machine.handle(Steady(20), Event::Answer { id, answer: answer_here("ls_1") });
        let Some(Effect::ReadQueue { call, .. }) = effects.first() else { panic!("{effects:?}") };
        let gone = Event::QueueRead { call: *call, answer: Err(ReadFailure::Gone) };
        let effects = machine.handle(Steady(30), gone);
        let told = effects.iter().any(|effect| matches!(effect, Effect::Notify(_)));
        assert_eq!(outcomes(&effects), [(7, if told { Failed } else { GivenUp })], "{effects:?}");
    }

    #[test]
    fn a_start_here_that_a_newer_one_replaces_is_given_up() {
        let mut machine = with_queue(false);
        let first = called(&mut machine, 10, 7, Press::Play);
        machine.handle(Steady(20), Event::Answer { id: first, answer: answer_here("ls_1") });
        let load = Press::Load { what: lane::Load::Album("al".into()), index: 0, position_ms: 0 };
        let second = called(&mut machine, 30, 8, load);
        let effects = machine.handle(Steady(40), Event::Answer { id: second, answer: answer_here("ls_2") });
        assert_eq!((outcomes(&effects), open(&machine)), (vec![(7, GivenUp)], vec![8]));
        assert_eq!(outcomes(&shown_as_player(&mut machine, 50, 10, 5)), [(8, Done)]);
    }

    #[test]
    fn a_press_that_waits_for_a_start_here_keeps_its_id() {
        let mut machine = with_queue(false);
        let id = called(&mut machine, 10, 7, Press::Play);
        machine.handle(Steady(20), Event::Answer { id, answer: answer_here("ls_1") });
        assert_eq!(outcomes(&machine.handle(Steady(30), Event::Press(PressId(8), Press::Next))), []);
        let mut waiting = open(&machine);
        waiting.sort_unstable();
        assert_eq!(waiting, [7, 8]);
        let mut ended = outcomes(&machine.handle(Steady(40), Event::Unauthorized));
        ended.sort_unstable_by_key(|(id, _)| *id);
        assert_eq!(ended, [(7, GivenUp), (8, GivenUp)]);
    }

    /// The other device plays until the music sounds here, so this Pause is one for Segno.
    #[test]
    fn a_pause_while_the_music_moves_here_waits_for_the_answer() {
        for (answer, outcome) in [(Ok(()), Done), (Err("no_answer".to_owned()), Failed)] {
            let mut machine = elsewhere();
            let takeover = serde_json::json!({ "commandId": "c_9", "queueId": "q_1", "action": "takeover", "args": {},
                "lease": { "leaseId": "ls_2", "deviceId": "me", "renewMs": 30_000 },
                "playback": { "currentIndex": 0, "positionMs": 0 } });
            let command = Box::new(serde_json::from_value(takeover).unwrap());
            machine.handle(Steady(10), Event::Frame { id: 4, frame: Frame::Command { command, sent: None } });
            let call = called(&mut machine, 20, 7, Press::Pause);
            assert_eq!(open(&machine), [7]);
            assert_eq!(outcomes(&machine.handle(Steady(30), sent_on(&call))), []);
            assert_eq!(outcomes(&machine.handle(Steady(40), result(&call, answer))), [(7, outcome)]);
        }
    }

    #[test]
    fn what_changes_nothing_is_done_at_once() {
        for press in [Press::PlayHere, Press::PauseHere] {
            let effects = playing().handle(Steady(100), Event::Press(PressId(7), press));
            assert!(outcomes(&effects).contains(&(7, Done)), "{effects:?}");
        }
        let effects = with_queue(true).handle(Steady(5), Event::Press(PressId(7), Press::Previous));
        assert_eq!(outcomes(&effects), [(7, GivenUp)], "a queue that ran to its end has no place to go to");
    }

    /// Only that seek itself takes its place back, not a notice about something else.
    #[test]
    fn a_seek_keeps_its_place_when_another_press_fails() {
        let mut machine = elsewhere();
        let other = called(&mut machine, 10, 1, Press::Shuffle(true));
        machine.handle(Steady(11), sent_on(&other));
        let seek = called(&mut machine, 20, 2, Press::Seek { position_ms: 90_000 });
        machine.handle(Steady(21), sent_on(&seek));
        let cannot = || Err("cannot_play".to_owned());
        machine.handle(Steady(30), result(&other, cannot()));
        assert_eq!(machine.place().unwrap().position_ms, 90_000);
        machine.handle(Steady(40), result(&seek, cannot()));
        assert_ne!(machine.place().unwrap().position_ms, 90_000);
    }
}
