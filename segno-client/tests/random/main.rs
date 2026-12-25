//! Two computers, a small Segno and a bad network, in thousands of random runs on a simulated clock
//! (`docs/architecture.md` §12). `FROM=… RUNS=…` chooses other seeds. A play may be counted once too
//! often or not at all in about 1 run of 1,000: when both computers play parts of a song, each knows only its own, and a
//! song may end within seconds of the limit. So few are let pass. What plays, and a pause, must be right in every run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod segno;

use std::{cmp::Reverse, collections::BinaryHeap};

use segno::{Segno, length, name, stamp};
use segno_client::{
    api::{QueueCommand, Time},
    http::Code,
    machine::{
        Effect, Event, Frame, Machine, Steady,
        holder::{CallId, ReadFailure, Sound, Write, WriteFailure},
        lane::{Failure, Load, Outcome, Press, PressId},
        link::Why,
        plays::Verdict,
    },
    player::{self, Reason, StartId},
};
use serde_json::Value;

const STEP: u64 = 1_000;
/// The last line of a run in which everything but the number of plays was checked and right.
const PLAYS_ONLY: &str = "everything but the plays is right";

struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % end
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// What a request asks of Segno.
#[derive(Debug, Clone)]
enum Ask {
    Press(String, Press),
    Read(CallId, String),
    Write(CallId, Write),
    Lease,
    Play { song: String, started: u64 },
}

#[derive(Debug)]
enum Happens {
    To(usize, Event),
    /// The timer with this number.
    Timer(usize, u64),
    Arrives {
        from: usize,
        ask: Ask,
        answered: bool,
    },
    Pushed {
        to: usize,
        channel: u64,
        kind: &'static str,
        data: Value,
        sent: u64,
    },
    Opened {
        device: usize,
        channel: u64,
    },
    Starts(usize, StartId, bool),
    Player(usize, StartId, u64),
    Cut(usize, u64),
    Mended(usize),
    Wakes(usize),
    User(usize),
}

struct Entry(u64, u64, Happens);

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        (self.0, self.1) == (other.0, other.1)
    }
}
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Entry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.0, self.1).cmp(&(other.0, other.1))
    }
}

/// A computer with its scripted player.
struct Computer {
    machine: Machine,
    timer: u64,
    /// The push channel's number while it is open.
    channel: Option<u64>,
    /// Commands it missed: Segno's event window brings them after a reconnect (§11.1).
    window: Vec<(Value, u64)>,
    cut: bool,
    asleep: Option<u64>,
    /// What it could not notice while it slept.
    missed: Vec<Happens>,
    song: Option<(StartId, String)>,
    next: Option<(StartId, String)>,
    ms: u64,
    sounds: bool,
    /// Where an earlier start of the player's clock ended.
    round: u64,
    /// The presses without an outcome.
    open: Vec<PressId>,
    /// Paused with `PauseHere`, and nothing since that could start music here.
    quiet: bool,
}

/// Which computer plays which song.
type Sounds = Vec<(usize, String)>;

struct World {
    now: u64,
    count: u64,
    random: Random,
    events: BinaryHeap<Reverse<Entry>>,
    computers: [Computer; 2],
    segno: Segno,
    faults: bool,
    presses: bool,
    log: Vec<String>,
    /// Since when both sound while both are connected.
    both: Option<u64>,
    /// Every second of music heard.
    heard: Vec<(String, (usize, StartId))>,
}

impl World {
    fn new(seed: u64) -> Self {
        let computer = |number: u64| Computer {
            machine: Machine::new(seed * 2 + number),
            timer: 0,
            channel: None,
            window: Vec::new(),
            cut: false,
            asleep: None,
            missed: Vec::new(),
            song: None,
            next: None,
            ms: 0,
            sounds: false,
            round: 0,
            open: Vec::new(),
            quiet: false,
        };
        let mut world = Self {
            now: 0,
            count: 0,
            random: Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            events: BinaryHeap::new(),
            computers: [computer(0), computer(1)],
            segno: Segno::new(),
            faults: true,
            presses: true,
            log: Vec::new(),
            both: None,
            heard: Vec::new(),
        };
        for device in 0..2 {
            world.plan(0, Happens::To(device, Event::Connect));
            world.plan(3_000, Happens::User(device));
        }
        world
    }

    fn plan(&mut self, wait: u64, what: Happens) {
        self.count += 1;
        self.events.push(Reverse(Entry(self.now + wait, self.count, what)));
    }

    fn note(&mut self, text: String) {
        self.log.push(format!("{:>8.3} {text}", self.now as f64 / 1000.0));
    }

    fn delay(&mut self) -> u64 {
        match self.random.below(20) {
            0 if self.faults => 500 + self.random.below(5_000),
            1..=4 => 50 + self.random.below(300),
            _ => 2 + self.random.below(30),
        }
    }

    fn run_until(&mut self, end: u64) {
        let mut at_once = 0;
        while let Some(Reverse(entry)) = self.events.peek() {
            if entry.0 > end {
                break;
            }
            let Some(Reverse(Entry(time, _, what))) = self.events.pop() else { break };
            at_once = if time == self.now { at_once + 1 } else { 0 };
            assert!(at_once < 500, "it goes round and round");
            self.now = time;
            self.segno.pass(time);
            self.push_out();
            self.happens(what);
            self.push_out();
            self.look();
        }
        self.now = end;
        self.segno.pass(end);
        self.push_out();
    }

    fn look(&mut self) {
        let connected = self.computers.iter().all(|it| it.channel.is_some() && it.asleep.is_none());
        if connected && self.computers.iter().all(|it| it.sounds) {
            let since = *self.both.get_or_insert(self.now);
            assert!(self.now - since <= 32_000, "both sound for {} ms", self.now - since);
        } else {
            self.both = None;
        }
        for computer in &self.computers {
            if let Some((_, song)) = computer.song.as_ref().filter(|_| computer.sounds) {
                let here = computer.machine.here().map(|here| here.song_id);
                assert_eq!(here.as_ref(), Some(song), "left: what plays for the machine, right: what sounds");
            }
        }
    }

    fn push_out(&mut self) {
        for text in std::mem::take(&mut self.segno.log) {
            self.note(text);
        }
        for (to, kind, data) in std::mem::take(&mut self.segno.out) {
            let Some(channel) = self.computers[to].channel else {
                self.missed(to, kind, data, self.now);
                continue;
            };
            // In order: every frame takes the same time.
            self.plan(15, Happens::Pushed { to, channel, kind, data, sent: self.now });
        }
    }

    fn missed(&mut self, to: usize, kind: &str, data: Value, sent: u64) {
        if kind == "command" {
            self.computers[to].window.push((data, sent));
        }
    }

    fn happens(&mut self, what: Happens) {
        let to = match &what {
            Happens::To(to, _)
            | Happens::Timer(to, _)
            | Happens::Pushed { to, .. }
            | Happens::Starts(to, ..)
            | Happens::Player(to, ..) => Some(*to),
            _ => None,
        };
        if let Some(to) = to
            && self.computers[to].asleep.is_some()
        {
            self.computers[to].missed.push(what);
            return;
        }
        match what {
            Happens::To(device, event) => self.tell(device, event),
            Happens::Timer(device, number) => {
                if self.computers[device].timer == number {
                    self.tell(device, Event::Time);
                }
            }
            Happens::Arrives { from, ask, answered } => self.arrives(from, ask, answered),
            Happens::Pushed { to, channel, kind, data, sent } => {
                if self.computers[to].channel == Some(channel) {
                    self.pushed(to, kind, &data, sent);
                } else {
                    self.missed(to, kind, data, sent);
                }
            }
            Happens::Opened { device, channel } => {
                if self.computers[device].cut {
                    let why = Why::NoAnswer;
                    return self.tell(device, Event::Closed { code: None, why });
                }
                self.computers[device].channel = Some(channel);
                self.count += 1;
                let hello = Frame::Hello { heartbeat_ms: 25_000, device_id: name(device) };
                self.tell(device, Event::Frame { id: self.count, frame: hello });
                self.segno.connected(self.now, device);
                for (data, sent) in std::mem::take(&mut self.computers[device].window) {
                    self.plan(15, Happens::Pushed { to: device, channel, kind: "command", data, sent });
                }
            }
            Happens::Starts(device, start, works) => self.starts(device, start, works),
            Happens::Player(device, start, round) => self.player(device, start, round),
            Happens::Cut(device, length) => {
                self.note(format!("d{device} is cut off for {length}"));
                self.computers[device].cut = true;
                if self.computers[device].channel.take().is_some() {
                    self.segno.gone(self.now, device);
                    self.plan(20, Happens::To(device, Event::Closed { code: None, why: Why::NoAnswer }));
                }
                self.plan(length, Happens::Mended(device));
            }
            Happens::Mended(device) => {
                self.note(format!("d{device} is back"));
                self.computers[device].cut = false;
            }
            Happens::Wakes(device) => self.wakes(device),
            Happens::User(device) => self.user(device),
        }
    }

    fn sleeps(&mut self, device: usize, length: u64) {
        self.note(format!("d{device} sleeps for {length}"));
        self.computers[device].asleep = Some(self.now);
        self.computers[device].sounds = false;
        self.plan(length, Happens::Wakes(device));
    }

    fn wakes(&mut self, device: usize) {
        let computer = &mut self.computers[device];
        // It may have been woken before.
        let Some(slept) = computer.asleep.take() else { return };
        self.log.push(format!("{:>8.3} d{device} wakes", self.now as f64 / 1000.0));
        let computer = &mut self.computers[device];
        computer.sounds = computer.song.is_some();
        let missed = std::mem::take(&mut computer.missed);
        if self.now - slept > 5_000 && computer.channel.take().is_some() {
            self.segno.gone(self.now, device);
        }
        self.tell(device, Event::Slept);
        for what in missed {
            self.happens(what);
        }
    }

    fn user(&mut self, device: usize) {
        if !self.presses {
            return;
        }
        let wait = if self.random.chance(35) { self.random.below(1_500) } else { self.random.below(45_000) };
        self.plan(wait, Happens::User(device));
        if self.computers[device].asleep.is_some() {
            return;
        }
        match self.random.below(40) {
            0 if !self.computers[device].cut => {
                let length =
                    self.random.below(if self.random.0.is_multiple_of(3) { 200_000 } else { 15_000 });
                self.plan(0, Happens::Cut(device, length));
            }
            1 => {
                let length = 11_000 + self.random.below(120_000);
                self.sleeps(device, length);
            }
            _ => {
                let press = self.any_press();
                self.press(device, press);
            }
        }
    }

    fn any_press(&mut self) -> Press {
        match self.random.below(13) {
            12 => Press::PauseHere,
            0..=2 => Press::Play,
            3 => Press::PlayHere,
            4 | 5 => Press::Pause,
            6 => Press::Next,
            7 => Press::Previous,
            8 => Press::Seek { position_ms: self.random.below(60_000) },
            9 => Press::Load {
                what: Load::Album("al".into()),
                index: self.random.below(5) as usize,
                position_ms: 0,
            },
            _ => Press::Transfer { device_id: name(self.random.below(2) as usize) },
        }
    }

    fn press(&mut self, device: usize, press: Press) {
        self.note(format!("d{device} presses {press:?}"));
        let pauses_here = press == Press::PauseHere;
        self.computers[device].quiet = pauses_here || self.computers[device].quiet && !press.can_start();
        self.count += 1;
        let id = PressId(self.count);
        self.computers[device].open.push(id);
        self.tell(device, Event::Press(id, press));
        assert!(!pauses_here || self.computers[device].song.is_none(), "it still plays here");
    }

    fn tell(&mut self, device: usize, event: Event) {
        let effects = self.computers[device].machine.handle(Steady(self.now + 1_000_000), event);
        let failed = |effect: &Effect| matches!(effect, Effect::Pressed { outcome: Outcome::Failed, .. });
        let told = effects.iter().any(|effect| matches!(effect, Effect::Notify(_)));
        assert!(told || !effects.iter().any(failed), "a press failed without a word");
        for effect in effects {
            self.carry_out(device, effect);
        }
        let computer = &self.computers[device];
        let mut known: Vec<_> = computer.machine.presses().collect();
        known.sort_unstable();
        assert_eq!(
            known, computer.open,
            "left: the presses the machine knows, right: those without an outcome"
        );
    }

    fn ask(&mut self, from: usize, ask: Ask) {
        let cut = self.computers[from].cut;
        let lost = cut || (self.faults && self.random.chance(4));
        let wait = self.delay();
        if lost {
            // The request itself, or only its answer.
            if !cut && self.random.chance(60) {
                self.plan(wait, Happens::Arrives { from, ask: ask.clone(), answered: false });
            }
            let wait = 5 + self.random.below(4_000);
            self.no_answer(from, ask, wait);
        } else {
            self.plan(wait, Happens::Arrives { from, ask, answered: true });
        }
    }

    fn no_answer(&mut self, to: usize, ask: Ask, wait: u64) {
        let event = match ask {
            Ask::Press(id, _) => Event::Answer { id, answer: Err(Failure::NoAnswer) },
            Ask::Read(call, _) => Event::QueueRead { call, answer: Err(ReadFailure::NoAnswer) },
            Ask::Write(call, _) => Event::Written { call, answer: Err(WriteFailure::NoAnswer) },
            Ask::Lease => Event::LeaseRead(None),
            // The outbox sends it again.
            play @ Ask::Play { .. } => {
                return self.plan(5_000, Happens::Arrives { from: to, ask: play, answered: true });
            }
        };
        self.plan(wait, Happens::To(to, event));
    }

    fn carry_out(&mut self, device: usize, effect: Effect) {
        match effect {
            Effect::OpenPush { .. } => {
                self.count += 1;
                let channel = self.count;
                if self.computers[device].channel.take().is_some() {
                    self.segno.gone(self.now, device);
                }
                let wait = self.delay();
                self.plan(wait, Happens::Opened { device, channel });
            }
            Effect::DropPush => {
                if self.computers[device].channel.take().is_some() {
                    self.segno.gone(self.now, device);
                }
            }
            Effect::WakeAt(time) => {
                self.count += 1;
                self.computers[device].timer = self.count;
                let wait = time.0.saturating_sub(self.now + 1_000_000);
                self.plan(wait, Happens::Timer(device, self.count));
            }
            Effect::Call { id, press } => self.ask(device, Ask::Press(id, press)),
            Effect::ReadQueue { call, queue_id } => self.ask(device, Ask::Read(call, queue_id)),
            Effect::Write { call, write } => {
                self.note(format!(
                    "d{device} writes {:?} {:?} if {:?}",
                    write.body, write.command, write.if_match
                ));
                self.ask(device, Ask::Write(call, write));
            }
            Effect::ReadLease => self.ask(device, Ask::Lease),
            Effect::Play(Verdict::Unseen(play)) => {
                self.note(format!("d{device} keeps {play:?}"));
                let started = play.started.0 - 1_000_000;
                self.ask(device, Ask::Play { song: play.song_id, started });
            }
            Effect::Sound(sound) => self.sound(device, sound),
            Effect::Notify(notice) => self.note(format!("d{device} says {notice:?}")),
            Effect::Pressed { id, outcome } => {
                self.note(format!("d{device}: {id:?} is {outcome:?}"));
                let open = &mut self.computers[device].open;
                let place = open.iter().position(|open| *open == id);
                open.remove(place.expect("a press gets one outcome only"));
            }
            _ => {}
        }
    }

    fn arrives(&mut self, from: usize, ask: Ask, answered: bool) {
        let event = match &ask {
            Ask::Press(id, press) => {
                let answer = self.segno.press(self.now, from, id, press);
                self.note(format!(
                    "segno: d{from} {press:?} -> {:?}",
                    answer.as_ref().map(|it| it["outcome"].clone())
                ));
                let answer = answer.map(|answer| serde_json::from_value(answer).unwrap());
                let refused = |code| {
                    Failure::Refused(match code {
                        "device_offline" => Code::DeviceOffline,
                        code => Code::Other(code.into()),
                    })
                };
                Event::Answer { id: id.clone(), answer: answer.map_err(refused) }
            }
            Ask::Read(call, queue) => {
                let answer = self.segno.read(queue, from).map(|queue| serde_json::from_value(queue).unwrap());
                Event::QueueRead { call: *call, answer: answer.ok_or(ReadFailure::Gone) }
            }
            Ask::Write(call, write) => {
                let answer = self.segno.write(self.now, from, write);
                let shown = answer.as_ref().map(|it| it["version"].clone()).map_err(|(code, _)| *code);
                self.note(format!("segno: d{from} {:?} -> {shown:?}", write.body));
                let answer = answer.map(|queue| serde_json::from_value(queue).unwrap());
                let answer = answer.map_err(|(code, current)| match code {
                    "lease_lost" => WriteFailure::Lost,
                    _ => WriteFailure::Conflict(serde_json::from_value(current).unwrap()),
                });
                Event::Written { call: *call, answer }
            }
            Ask::Lease => {
                Event::LeaseRead(Some(serde_json::from_value(self.segno.view(Some(from))).unwrap()))
            }
            Ask::Play { song, started } => return self.segno.upload(self.now, from, song, *started),
        };
        if answered {
            let wait = self.delay();
            if self.computers[from].cut {
                self.no_answer(from, ask, 100);
            } else {
                self.plan(wait, Happens::To(from, event));
            }
        }
    }

    fn pushed(&mut self, to: usize, kind: &str, data: &Value, sent: u64) {
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_owned();
        let frame = match kind {
            "live" => Frame::Live(serde_json::from_value(data.clone()).unwrap()),
            "command" => {
                self.note(format!("d{to} is told to {} {}", data["action"], data["args"]));
                let command: Box<QueueCommand> = serde_json::from_value(data.clone()).unwrap();
                self.computers[to].quiet &= command.lease.is_none();
                Frame::Command { command, sent: Some(Time(stamp(sent))) }
            }
            "done" => Frame::Result { command_id: text("commandId"), result: Ok(()) },
            _ => Frame::Result { command_id: text("commandId"), result: Err(text("reason")) },
        };
        self.count += 1;
        self.tell(to, Event::Frame { id: self.count, frame });
    }

    // ---- The player

    fn sound(&mut self, device: usize, sound: Sound) {
        let computer = &mut self.computers[device];
        match sound {
            Sound::Load { current, next, at_ms, .. } => {
                assert!(!computer.quiet, "it starts after a pause here");
                computer.sounds = false;
                computer.song = Some((current.start, current.song_id));
                computer.next = next.map(|next| (next.start, next.song_id));
                computer.ms = at_ms;
                computer.round += 1;
                let (works, starts) = (!self.random.chance(3), !self.random.chance(2));
                let wait = if self.random.chance(5) {
                    self.random.below(9_000)
                } else {
                    40 + self.random.below(400)
                };
                if starts || !self.faults {
                    self.plan(wait, Happens::Starts(device, current.start, works || !self.faults));
                }
            }
            Sound::SetNext(next) => {
                computer.next = next.map(|next| (next.start, next.song_id));
                let next = computer.next.as_ref().map(|next| next.0);
                self.plan(3, Happens::To(device, Event::Player(player::Event::NextIs(next))));
            }
            Sound::Seek { ms } => computer.ms = ms,
            Sound::Stop | Sound::FadeOut => {
                computer.sounds = false;
                (computer.song, computer.next) = (None, None);
                computer.round += 1;
            }
        }
    }

    fn starts(&mut self, device: usize, start: StartId, works: bool) {
        let computer = &mut self.computers[device];
        if computer.song.as_ref().is_none_or(|song| song.0 != start) {
            return;
        }
        if !works {
            computer.song = None;
            let ms = computer.ms;
            let reason = if self.random.chance(2) { Reason::Broken } else { Reason::Unplayable };
            let is_busy = self.random.chance(25);
            let failed = player::Event::Failed { start, ms, reason };
            let said = if is_busy { player::Event::Busy(start) } else { failed };
            return self.tell(device, Event::Player(said));
        }
        computer.sounds = true;
        let round = computer.round;
        self.note(format!("d{device} sounds: {:?}", self.computers[device].song));
        self.tell(device, Event::Player(player::Event::Sounding(start)));
        self.plan(STEP, Happens::Player(device, start, round));
    }

    /// A second of music.
    fn player(&mut self, device: usize, start: StartId, round: u64) {
        let computer = &mut self.computers[device];
        if computer.round != round || !computer.sounds {
            return;
        }
        let Some((current, song)) = computer.song.clone().filter(|song| song.0 == start) else { return };
        computer.ms += STEP;
        self.heard.push((song.clone(), (device, start)));
        let ms = computer.ms;
        if ms < length(&song) {
            self.plan(STEP, Happens::Player(device, start, round));
            return self.tell(device, Event::Player(player::Event::Place { start, ms }));
        }
        match computer.next.take() {
            Some((next, song)) => {
                (computer.song, computer.ms) = (Some((next, song)), 0);
                self.plan(STEP, Happens::Player(device, next, round));
                self.tell(device, Event::Player(player::Event::Advanced { from: current, to: next }));
            }
            None => {
                (computer.song, computer.sounds) = (None, false);
                self.tell(device, Event::Player(player::Event::Ended(current)));
            }
        }
    }

    /// The network is good again and nobody presses anything.
    fn calm_down(&mut self) {
        self.faults = false;
        self.presses = false;
        for device in 0..2 {
            if self.computers[device].asleep.is_some() {
                self.wakes(device);
            }
            self.computers[device].cut = false;
        }
    }

    fn disagrees(&self) -> bool {
        let (sounds, shown) = self.playing();
        sounds != shown
    }

    fn check_agreement(&self) {
        let (sounds, shown) = self.playing();
        assert_eq!(sounds, shown, "left: what sounds, right: what Segno shows");
    }

    fn playing(&self) -> (Sounds, Sounds) {
        let sounds: Vec<_> = (0..2)
            .filter(|device| self.computers[*device].sounds)
            .map(|device| (device, self.computers[device].song.clone().unwrap().1))
            .collect();
        let shown: Vec<_> = self.segno.playing().into_iter().collect();
        (sounds, shown)
    }

    /// No play counts twice, and none is lost.
    fn check_plays(&self) {
        for song in "abcdefghijklmno".chars().map(String::from) {
            let counted = self.segno.plays.iter().filter(|play| play.0 == song).count() as u64;
            let heard: Vec<_> =
                self.heard.iter().filter(|heard| heard.0 == song).map(|heard| heard.1).collect();
            let limit = length(&song) / 2;
            if limit > 60_000 {
                let ms = heard.len() as u64 * STEP;
                assert!(
                    counted * (limit - 36_000) <= ms,
                    "{song} counts {counted} times but was heard for {ms} ms"
                );
            }
            // What still plays counts with the next heartbeat.
            let still = |(device, start): (usize, StartId)| {
                self.computers[device].song.as_ref().is_some_and(|song| song.0 == start)
            };
            let heard: Vec<_> = heard.into_iter().filter(|start| !still(*start)).collect();
            let longest =
                heard.iter().map(|start| heard.iter().filter(|other| *other == start).count()).max();
            let longest = longest.unwrap_or_default() as u64 * STEP;
            assert!(
                counted > 0 || longest < limit + 5_000,
                "{song} was heard for {longest} ms and does not count"
            );
        }
    }
}

fn run(seed: u64, log: &mut Vec<String>) {
    let mut world = World::new(seed);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let length = 30_000 + world.random.below(500_000);
        world.run_until(length);
        world.calm_down();
        let ends_with_pause = world.random.chance(50);
        if ends_with_pause {
            // After the slowest request of before, which could still overtake it.
            let (wait, device) = (6_000 + world.random.below(12_000), world.random.below(2) as usize);
            world.run_until(length + wait);
            world.press(device, Press::Pause);
            if world.random.chance(50) {
                let between = match world.any_press() {
                    Press::Pause => Press::Load { what: Load::Album("al".into()), index: 0, position_ms: 0 },
                    press => press,
                };
                for press in [between, Press::Pause] {
                    let quick = world.now + world.random.below(30);
                    world.run_until(quick);
                    world.press(device, press);
                }
            }
        }
        world.run_until(length + 100_000);
        if world.disagrees() {
            // A song may just have changed.
            world.run_until(length + 102_000);
        }
        world.check_agreement();
        assert!(world.computers.iter().all(|it| it.open.is_empty()), "every press gets an outcome");
        if ends_with_pause {
            assert_eq!(world.segno.playing(), None, "it plays after the last Pause");
        }
        world.log.push(PLAYS_ONLY.into());
        world.check_plays();
    }));
    *log = std::mem::take(&mut world.log);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn random_runs() {
    let number = |name: &str| std::env::var(name).ok().and_then(|value| value.parse::<u64>().ok());
    let seeds = match number("SEED") {
        Some(seed) => seed..seed + 1,
        None => number("FROM").unwrap_or(1)..number("RUNS").unwrap_or(1_500) + 1,
    };
    let threads = 4;
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for thread in 0..threads {
            let (seeds, failed) = (seeds.clone(), &failed);
            scope.spawn(move || {
                for seed in seeds.filter(|seed| seed % threads == thread) {
                    let mut log = Vec::new();
                    let result =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(seed, &mut log)));
                    if let Err(panic) = result {
                        let why = panic.downcast_ref::<String>().cloned().unwrap_or_default();
                        log.push(why);
                        failed.lock().unwrap().push((seed, log));
                    }
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap();
    let counted_wrong = |(_, log): &(u64, Vec<String>)| log.iter().any(|line| line == PLAYS_ONLY);
    let runs = usize::try_from(seeds.end - seeds.start).unwrap();
    if runs > 1 && failed.len() <= 1 + runs / 500 && failed.iter().all(counted_wrong) {
        failed.clear();
    }
    failed.sort_by_key(|(_, log)| log.len());
    if let Some((seed, log)) = failed.first() {
        let (count, end) = (failed.len(), log[log.len().saturating_sub(80)..].join("\n"));
        let seeds: Vec<u64> = failed.iter().take(20).map(|(seed, _)| *seed).collect();
        panic!("{end}\n{count} runs failed; the shortest is SEED={seed}, the first of {seeds:?}");
    }
}
