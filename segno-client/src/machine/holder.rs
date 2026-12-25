//! Playing on this computer: grants, starts, writes, pauses, outages (`docs/architecture.md` §4, api §7.4 to §7.9).

use std::collections::VecDeque;

use super::{
    Steady,
    lane::{Notice, Outcome, Press, PressId},
    list::{Gain, List, is_playing},
    live::Anchor,
    plays::{Current, Plays, Verdict},
};
use crate::{
    api::{Action, Lease, LiveView, Queue, QueueCommand, QueueWithSongs, Time},
    http::Code,
    player::{self, StartId, Why},
};

/// An own start without sound is given up after this time.
const START_MS: u64 = 10_000;
/// Segno gives a routed start up after this time (`connect.resultTimeoutMs`).
const ROUTED_START_MS: u64 = 6_000;
/// So long before that no sound starts any more, and so long after it the answer is waited for.
const MARGIN_MS: u64 = 1_000;
/// A write without an answer is given up after this time.
const WRITE_MS: u64 = 5_000;
const RETRY_MS: [u64; 4] = [1_000, 2_000, 5_000, 10_000];
/// `finished` later than this would start the DJ long after the music ended.
const FINISHED_MS: u64 = 10_000;
/// A place that stands still so long means that there is no sound.
const SILENT_MS: u64 = 5_000;
/// A start closer to the end could be over before it is heard.
const END_MS: u64 = 2_000;
/// Previous restarts the song after this time.
const RESTART_MS: u64 = 3_000;
/// A press is not carried out later than this.
const PRESS_MS: u64 = 10_000;
/// The player reports its place at least this often.
const REPORT_MS: u64 = 1_000;
/// Segno's place and the one here differ by less than this when nobody has moved it.
const SAME_PLACE_MS: u64 = 3_000;

/// So long after another device stopped, a start here still counts as taking its music over.
const MOVED_MS: u64 = 3_000;
/// When so many songs fail one after the other, the music stops.
const TOO_MANY: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallId(pub u64);

/// Why the track changed (§7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Auto,
    Next,
    Previous,
    Jump,
    Repeat,
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub index: usize,
    pub song_id: String,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Track {
        place: Place,
        cause: Cause,
        playing: bool,
    },
    Seek {
        ms: u64,
    },
    Heartbeat {
        ms: u64,
    },
    /// Without a place Segno keeps its own.
    Paused(Option<Place>),
    /// Changes nothing, for a start that has no place yet to name in a heartbeat.
    Playing,
    /// The queue ran to its end; the lease goes with it (§7.7).
    Finished(Place),
}

impl Place {
    /// The song may have another number by now. `false` when it is gone.
    fn renumber(&mut self, queue: &Queue) -> bool {
        nearest(queue, &self.song_id, self.index).inspect(|index| self.index = *index).is_some()
    }
}

/// The copy of the song that is the nearest to `index`.
fn nearest(queue: &Queue, song_id: &str, index: usize) -> Option<usize> {
    let copies = (0..queue.items.len()).filter(|copy| queue.items[*copy] == song_id);
    copies.min_by_key(|copy| copy.abs_diff(index))
}

impl Body {
    fn place(&mut self) -> Option<&mut Place> {
        match self {
            Self::Track { place, .. } | Self::Finished(place) | Self::Paused(Some(place)) => Some(place),
            _ => None,
        }
    }
}

/// What this computer plays. Segno's view follows a moment later.
#[derive(Debug, Clone, PartialEq)]
pub struct Here {
    /// Its row in the list that is shown with it. `None`: the song is not in that list, or another queue is shown.
    pub index: Option<usize>,
    pub song_id: String,
    pub place: Anchor,
    /// Not any more once it has paused and Segno is yet to know (REQ-PLY-13).
    pub playing: bool,
    /// What the player was told for this song. An edit of the queue does not change it any more.
    pub gain: Option<Gain>,
}

/// `PATCH /queues/{id}/playback` (§7.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub queue_id: String,
    pub lease_id: String,
    pub if_match: Option<u64>,
    pub body: Body,
    /// The routed command that this write carries out, or refuses with a reason (§7.9.9).
    pub command: Option<(String, Option<&'static str>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WriteFailure {
    NoAnswer,
    /// Something else was written meanwhile. This is the queue now.
    Conflict(Box<Queue>),
    /// The lease or the queue is gone.
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFailure {
    NoAnswer,
    Gone,
}

/// A song for the player.
#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: StartId,
    pub song_id: String,
    pub gain: Gain,
    /// See `player::Media::suffix`.
    pub suffix: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sound {
    Load {
        current: Cue,
        next: Option<Cue>,
        at_ms: u64,
        fades_in: bool,
        why: Why,
    },
    SetNext(Option<Cue>),
    Seek {
        ms: u64,
    },
    /// Silent at once.
    Stop,
    /// For a Pause: the core counts it as silent from now on.
    FadeOut,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Reads the queue with its songs.
    Read {
        call: CallId,
        queue_id: String,
    },
    Write {
        call: CallId,
        write: Write,
    },
    Sound(Sound),
    Notify(Notice),
    /// Sends a press to Segno that belongs to one the user made. With its id when it is that one itself.
    Press(Press, Option<PressId>),
    /// What became of a press that this computer carries out itself.
    Over {
        of: PressId,
        outcome: Outcome,
    },
    ShowPlace,
    Play(Verdict),
}

/// The right to play, from Segno.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    lease_id: String,
    queue_id: String,
    renew_ms: u64,
    /// How long the lease lives without a write.
    life_ms: u64,
    granted_at: Option<Time>,
}

impl Grant {
    /// `None` for a lease that is not ours, which has no id.
    pub fn new(lease: &Lease, queue_id: &str) -> Option<Self> {
        let life = lease
            .expires_at
            .zip(lease.granted_at)
            .map(|(expires, granted)| expires.0.saturating_sub(granted.0));
        Some(Self {
            lease_id: lease.lease_id.clone()?,
            queue_id: queue_id.into(),
            renew_ms: lease.renew_ms.max(1_000),
            life_ms: life.unwrap_or(2 * lease.renew_ms + 10_000),
            granted_at: lease.granted_at,
        })
    }
}

/// Where a start begins.
#[derive(Debug, Clone)]
enum Begin {
    /// Where the queue was when Segno granted it. Its clock runs since then, but nothing was heard.
    Queue,
    /// With this song, whatever its number is by then.
    With(Place),
    At {
        index: usize,
        ms: u64,
    },
    /// The other device plays on until this one sounds.
    Moving {
        index: usize,
        ms: u64,
        at: Steady,
    },
}

#[derive(Debug)]
struct Routed {
    command: String,
    takeover: bool,
}

/// Something to do here: a press, or a routed command, each with its id.
#[derive(Debug, Clone, PartialEq)]
struct Deed {
    what: Do,
    command: Option<String>,
    of: Option<PressId>,
}

#[derive(Debug, Clone, PartialEq)]
enum Do {
    Pause,
    Next,
    Previous,
    Seek(u64),
    Jump { index: usize, song_id: Option<String>, ms: u64 },
}

#[derive(Debug)]
struct Starting {
    grant: Grant,
    /// `None` for an own press.
    routed: Option<Routed>,
    why: Why,
    begin: Begin,
    /// No sound after this moment.
    deadline: Steady,
    /// The read that is awaited, or what is loaded.
    step: Result<Loaded, CallId>,
    kept: Vec<Deed>,
    /// Commands of starts that this one took the place of. Their senders would wait in vain (§7.9.9).
    confirm: Vec<Confirmed>,
    /// So many songs one after the other could not be played.
    failed: usize,
}

#[derive(Debug)]
struct Loaded {
    list: List,
    version: u64,
    played_at: Option<Time>,
    index: usize,
    start: StartId,
    ms: u64,
    next: Option<(StartId, Prepared)>,
    cause: Cause,
    gain: Gain,
}

/// A song start that Segno has to be told.
#[derive(Debug, Clone, PartialEq)]
struct Started {
    index: usize,
    song_id: String,
    start: StartId,
    cause: Cause,
    command: Option<String>,
}

/// What Segno has confirmed.
#[derive(Debug, Clone)]
struct Told {
    index: usize,
    song_id: String,
    start: StartId,
}

/// A routed command, and why it was not carried out (§7.9.9).
type Confirmed = (String, Option<&'static str>);

#[derive(Debug, Clone, PartialEq)]
enum Sent {
    Track(Started),
    Seek(Option<String>),
    Heartbeat(Option<Confirmed>),
}

#[derive(Debug)]
struct Playing {
    grant: Grant,
    list: List,
    index: usize,
    start: StartId,
    place: Anchor,
    /// When the player last got on.
    moved: Steady,
    /// A song or a place in it that is not heard yet: it may still be on its way from Segno.
    loading: bool,
    /// What the player may go on with. The last one is the right one.
    prepared: Vec<(StartId, Option<Prepared>)>,
    /// What the player was told for the current song.
    gain: Gain,

    version: u64,
    /// Of the queue as Segno confirmed it last.
    played_at: Option<Time>,
    /// `None` until the start is confirmed.
    told: Option<Told>,
    /// Every load has it until then.
    why: Why,
    /// The confirmation of a takeover is not checked against a version.
    unchecked: bool,
    /// A routed start has to be confirmed by then.
    deadline: Option<Steady>,
    start_command: Option<String>,
    todo: VecDeque<Started>,
    seek: Option<Option<String>>,
    /// Commands that changed nothing and wait for a heartbeat.
    confirm: VecDeque<Confirmed>,
    flying: Option<(CallId, Sent, Steady)>,
    /// A song start without an answer. It may have arrived.
    doubt: Option<Started>,
    reading: Option<(CallId, Steady)>,
    /// The list changed, or something is to be found out.
    read_again: bool,
    /// A jump that does not fit the list here. The next read tells which of the two is out of date.
    jump: Option<Deed>,
    tries: usize,
    retry_at: Steady,
    heartbeat_at: Steady,
    /// When the last write that was answered was sent. Segno's count of the lease began no earlier.
    renewed: Steady,
    /// The user chose something here since the last answer.
    pressed: bool,
    kept: Vec<Deed>,
    /// So many songs one after the other could not be played to their end.
    failed: usize,
    /// Why the current song started, until it is heard.
    unheard: Option<Cause>,
}

/// The next song as the player has it, whatever became of the list since.
#[derive(Debug, Clone, PartialEq)]
struct Prepared {
    song_id: String,
    gain: Gain,
}

#[derive(Debug)]
struct Leaving {
    grant: Grant,
    /// What is still to be written, in order.
    bodies: VecDeque<Body>,
    /// One goes with each of them.
    commands: VecDeque<Confirmed>,
    /// The start that played last.
    last: Option<StartId>,
    /// The song that Segno was told last.
    told: Option<String>,
    /// `None` for the first attempt, which goes through whatever the version is.
    version: Option<u64>,
    /// The version Segno had here last. A second attempt is good for that one only.
    known: Option<u64>,
    flying: Option<(CallId, Steady)>,
    tries: usize,
    retry_at: Steady,
    since: Steady,
    /// When Pause was pressed here last.
    pressed: Option<Steady>,
    /// Another lease that nobody wants. It is given back next.
    unwanted: Option<(Grant, Option<Place>)>,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Following,
    Starting(Box<Starting>),
    Playing(Box<Playing>),
    Leaving(Box<Leaving>),
}

/// Whether another device plays, by Segno's live view.
#[derive(Debug, Default)]
enum Elsewhere {
    #[default]
    Never,
    Plays,
    Until(Steady),
}

#[derive(Debug)]
pub struct Holder {
    /// This computer's id at Segno.
    device_id: String,
    state: State,
    count: u64,
    /// The lease may be ended by the pause before it.
    overtook: Option<Steady>,
    elsewhere: Elsewhere,
    plays: Plays,
    /// Counts the starts.
    starts: u64,
}

type Effects = Vec<Effect>;

fn after(now: Steady, ms: u64) -> Steady {
    Steady(now.0 + ms)
}

impl Holder {
    /// Before Segno said what this computer is called there, nothing can be granted to it.
    pub fn new(device_id: String) -> Self {
        Self {
            device_id,
            state: State::Following,
            count: 0,
            overtook: None,
            elsewhere: Elsewhere::Never,
            plays: Plays::default(),
            starts: 0,
        }
    }

    pub fn is_called(&mut self, device_id: String) {
        self.device_id = device_id;
    }

    pub fn is_following(&self) -> bool {
        matches!(self.state, State::Following)
    }

    pub fn is_leaving(&self) -> bool {
        matches!(self.state, State::Leaving(_))
    }

    /// The end of the queue is still to be written.
    pub fn is_finishing(&self) -> bool {
        matches!(&self.state, State::Leaving(leaving) if leaving.is_finishing())
    }

    pub fn is_ours(&self, lease: &Lease) -> bool {
        !self.device_id.is_empty() && lease.device_id == self.device_id
    }

    /// The live view shows that Segno sees another player, or none. A heartbeat tells whether the lease is still ours.
    pub fn seen(&mut self, now: Steady, view: &LiveView, out: &mut Effects) {
        let holder =
            view.queue.as_ref().filter(|queue| is_playing(queue)).and_then(|queue| queue.lease.as_ref());
        if holder.is_some_and(|lease| lease.device_id != self.device_id) {
            self.elsewhere = Elsewhere::Plays;
        } else if matches!(self.elsewhere, Elsewhere::Plays) {
            self.elsewhere = Elsewhere::Until(now);
        }
        let State::Playing(playing) = &mut self.state else { return };
        let queue = view.queue.as_ref().filter(|queue| queue.id == playing.grant.queue_id);
        let lease = queue.and_then(|queue| queue.lease.as_ref());
        // The confirming write arrived, even if its answer never comes (architecture 4.2, rule 2). Reading the queue tells the rest.
        let is_same = lease.is_some_and(|lease| {
            lease.device_id == self.device_id
                // Segno sets a new time when it confirms a takeover.
                && (lease.granted_at.is_none() || lease.granted_at >= playing.grant.granted_at)
        });
        let confirmed = playing.unchecked || queue.is_some_and(|queue| queue.played_at > playing.played_at);
        if playing.told.is_none() && is_same && confirmed && queue.is_some_and(is_playing) {
            playing.deadline = None;
        }
        if playing.told.is_some() && lease.is_none_or(|lease| lease.device_id != self.device_id) {
            playing.heartbeat_at = now;
            self.go_on(now, out);
        }
    }

    /// The music comes from another device, or did a moment ago: the view that it moved can be faster than the grant.
    fn takes_over(&self, now: Steady) -> bool {
        match self.elsewhere {
            Elsewhere::Never => false,
            Elsewhere::Plays => true,
            Elsewhere::Until(end) => now.since(end) < MOVED_MS,
        }
    }

    /// Signed out: silent, and no write would count.
    pub fn signed_out(&mut self, out: &mut Effects) {
        if !self.is_following() {
            self.end(out);
        }
        self.empty(out);
    }

    /// The player keeps a paused song open for a while. After sleep and sign-out it does not.
    fn empty(&self, out: &mut Effects) {
        if !self.plays() {
            out.push(Effect::Sound(Sound::Stop));
        }
    }

    pub fn own_id(&self) -> &str {
        &self.device_id
    }

    pub fn is_own(&self, device_id: &str) -> bool {
        self.device_id == device_id
    }

    /// This computer is the player, or is about to be.
    pub fn plays(&self) -> bool {
        matches!(self.state, State::Starting(_) | State::Playing(_))
    }

    /// The start that goes on here, or the one the music comes from. A newer one has another number.
    pub fn start(&self) -> Option<u64> {
        self.plays().then_some(self.starts)
    }

    /// The presses that wait here: for the queue to be read, or read again.
    pub fn presses(&self) -> impl Iterator<Item = PressId> {
        let (kept, jump) = match &self.state {
            State::Starting(starting) => (starting.kept.as_slice(), None),
            State::Playing(playing) => (playing.kept.as_slice(), playing.jump.as_ref()),
            State::Following | State::Leaving(_) => (&[][..], None),
        };
        kept.iter().chain(jump).filter_map(|deed| deed.of)
    }

    /// The start or the playing that they wait for ends.
    fn give_up_presses(&self, out: &mut Effects) {
        out.extend(self.presses().map(|of| Effect::Over { of, outcome: Outcome::GivenUp }));
    }

    /// What to show in place of Segno's echo of it, next to this queue.
    pub fn here(&self, shown: Option<&Queue>) -> Option<Here> {
        match &self.state {
            State::Playing(playing) => {
                let index = shown.and_then(|queue| playing.row(queue));
                let song_id = playing.list.song_id(playing.index)?.to_owned();
                let gain = Some(playing.gain);
                Some(Here { index, song_id, place: playing.place, playing: true, gain })
            }
            State::Leaving(leaving) => {
                let place = leaving.bodies.iter().rev().find_map(|body| match body {
                    Body::Track { place, .. } | Body::Paused(Some(place)) => Some(place.clone()),
                    _ => None,
                })?;
                let still =
                    Anchor { position_ms: place.ms, at: leaving.since, running: false, duration_ms: 0 };
                let shown = shown.filter(|queue| queue.id == leaving.grant.queue_id);
                Some(Here {
                    index: shown.and_then(|queue| nearest(queue, &place.song_id, place.index)),
                    song_id: place.song_id,
                    place: still,
                    playing: false,
                    gain: None,
                })
            }
            State::Following | State::Starting(_) => None,
        }
    }

    /// The place in the queue here, for what has no row in the shown one.
    pub fn index(&self) -> Option<usize> {
        match &self.state {
            State::Playing(playing) => Some(playing.index),
            _ => None,
        }
    }

    /// Where a start in the shown queue waits for its sound. Segno's clock runs since the grant, but nothing is heard.
    /// `None` while another device plays on until this one sounds.
    pub fn waits_at(&self, shown: &Queue) -> Option<u64> {
        let State::Starting(starting) = &self.state else { return None };
        let is_takeover = starting.routed.as_ref().is_some_and(|routed| routed.takeover);
        if is_takeover || starting.grant.queue_id != shown.id {
            return None;
        }
        let (index, ms) = match (&starting.step, &starting.begin) {
            (Ok(loaded), _) => (loaded.index, loaded.ms),
            (Err(_), Begin::With(place)) => (place.index, place.ms),
            (Err(_), Begin::At { index, ms }) => (*index, *ms),
            (Err(_), Begin::Queue) => (shown.current_index, shown.position_ms),
            (Err(_), Begin::Moving { .. }) => return None,
        };
        // Otherwise the view still shows another song.
        (index == shown.current_index).then_some(ms)
    }

    /// Segno does not have everything yet that a press to it may depend on.
    pub fn is_unsettled(&self) -> bool {
        match &self.state {
            State::Playing(playing) => {
                let written = matches!(playing.flying, Some((_, Sent::Track(_) | Sent::Seek(_), _)));
                written || !playing.todo.is_empty() || playing.seek.is_some() || playing.doubt.is_some()
            }
            State::Leaving(_) => true,
            State::Following | State::Starting(_) => false,
        }
    }

    pub fn next_time(&self, now: Steady) -> Option<Steady> {
        self.own_time().into_iter().chain(self.plays.next_time(now)).min()
    }

    fn own_time(&self) -> Option<Steady> {
        match &self.state {
            State::Following => None,
            State::Starting(starting) => Some(starting.deadline),
            State::Playing(playing) => {
                let silent = after(playing.moved, playing.longest_silence());
                let waits = match (&playing.flying, &playing.reading) {
                    (Some((_, _, until)), _) | (None, Some((_, until))) => *until,
                    (None, None) if playing.has_news() => playing.retry_at,
                    (None, None) => playing.heartbeat_at.max(playing.retry_at),
                };
                [Some(silent), Some(waits), playing.deadline].into_iter().flatten().min()
            }
            State::Leaving(leaving) => {
                let next = leaving.flying.map_or(leaving.retry_at, |(_, until)| until);
                let finished = leaving.is_finishing().then(|| after(leaving.since, FINISHED_MS));
                finished.into_iter().chain([next]).min()
            }
        }
    }

    fn new_call(&mut self) -> CallId {
        self.count += 1;
        CallId(self.count)
    }

    fn new_start(&mut self) -> StartId {
        self.count += 1;
        StartId(self.count)
    }

    // ---- Grants (architecture §4.2)

    /// A later pause has ended this lease already, for example one from another device.
    pub fn is_over(&self, grant: &Grant, pressed: Steady) -> bool {
        matches!(&self.state, State::Leaving(leaving)
            if leaving.grant.lease_id == grant.lease_id && pressed < leaving.since)
    }

    /// Segno has granted this computer something newer since, so this lease is over (§7.9.4). Its answer was the slower one.
    pub fn is_older(&self, grant: &Grant) -> bool {
        let held = match &self.state {
            State::Following => return false,
            State::Starting(starting) => &starting.grant,
            State::Playing(playing) => &playing.grant,
            State::Leaving(leaving) => &leaving.grant,
        };
        grant.granted_at.is_some() && grant.granted_at < held.granted_at && grant.lease_id != held.lease_id
    }

    /// Play was pressed for exactly what plays here already: a new start would be heard as a gap.
    pub fn goes_on(&self, now: Steady, grant: &Grant, queue: &Queue) -> bool {
        let State::Playing(playing) = &self.state else { return false };
        playing.grant.lease_id == grant.lease_id
            && playing.grant.queue_id == queue.id
            && queue.current_index == playing.index
            && queue.items.get(playing.index).map(String::as_str) == playing.list.song_id(playing.index)
            && queue.position_ms_at.abs_diff(playing.place.position(now)) < SAME_PLACE_MS
    }

    pub fn granted_again(&mut self, now: Steady, queue: &Queue, out: &mut Effects) {
        if let State::Playing(playing) = &mut self.state {
            // The grant moved it, which says nothing about a write without an answer.
            playing.played_at = queue.played_at;
            // Whoever started it, now somebody here wants to hear it.
            playing.why = Why::Pressed;
        }
        self.read_again(now, out);
    }

    fn read_again(&mut self, now: Steady, out: &mut Effects) {
        if let State::Playing(playing) = &mut self.state {
            playing.read_again = true;
        }
        self.go_on(now, out);
    }

    /// An own press was answered with `play_here`. `place` is where Segno's clock began to run
    /// with that answer. It is not where the clock is by now: nothing was heard yet, so nothing may be left out.
    pub fn granted(&mut self, now: Steady, grant: Grant, place: Option<Place>, out: &mut Effects) {
        // A pause on its way ends this lease too when it is the same one.
        self.overtook = matches!(&self.state, State::Leaving(leaving)
            if leaving.flying.is_some() && leaving.grant.lease_id == grant.lease_id)
        .then_some(now);
        let begin = place.map_or(Begin::Queue, Begin::With);
        self.begin(now, grant, (None, Why::Pressed), begin, after(now, START_MS), out);
    }

    /// Nobody wants this lease any more. It is given back, unless something newer goes on here.
    /// With its place, because Segno's clock runs since the grant although nothing plays.
    pub fn unwanted(&mut self, now: Steady, grant: Grant, place: Option<Place>, out: &mut Effects) {
        let held = match &mut self.state {
            State::Following => return self.leave(now, grant, [Body::Paused(place)], None, None, out),
            State::Starting(starting) => &starting.grant,
            State::Playing(playing) => &playing.grant,
            State::Leaving(leaving) => {
                if grant.lease_id != leaving.grant.lease_id {
                    leaving.unwanted = Some((grant, place));
                }
                return;
            }
        };
        if grant.granted_at > held.granted_at && grant.lease_id != held.lease_id {
            // Segno took the older press for the newer one, and with it the lease held here.
            let press = Press::Switch { queue_id: held.queue_id.clone(), index: None, here: false };
            out.push(Effect::Press(press, None));
        }
    }

    fn begin(
        &mut self,
        now: Steady,
        grant: Grant,
        (routed, why): (Option<Routed>, Why),
        begin: Begin,
        deadline: Steady,
        out: &mut Effects,
    ) {
        if matches!(&self.state, State::Playing(playing) if playing.grant.lease_id != grant.lease_id) {
            self.ended_by_segno(now);
        }
        self.give_up_presses(out);
        self.starts += 1;
        let mut confirm = self.state.open_commands();
        confirm.retain(|(id, _)| routed.as_ref().is_none_or(|routed| routed.command != *id));
        if self.plays() {
            out.push(Effect::Sound(Sound::Stop));
        }
        let call = self.new_call();
        out.push(Effect::Read { call, queue_id: grant.queue_id.clone() });
        let starting = Starting {
            grant,
            routed,
            why,
            begin,
            deadline,
            step: Err(call),
            kept: Vec::new(),
            confirm,
            failed: 0,
        };
        self.state = State::Starting(Box::new(starting));
        out.push(Effect::ShowPlace);
    }

    /// `queue.command` (§7.9.8). `sent` is Segno's time when it left.
    pub fn command(&mut self, now: Steady, command: QueueCommand, sent: Option<Time>, out: &mut Effects) {
        let QueueCommand { command_id: id, queue_id, action, args, lease, playback, from, expires_at } =
            command;
        match action {
            Action::Stop => return self.stopped(now, &queue_id, args.lease_id.as_deref(), sent, out),
            Action::Items => {
                if matches!(&self.state, State::Playing(playing) if playing.grant.queue_id == queue_id) {
                    self.read_again(now, out);
                }
                return;
            }
            _ => {}
        }
        let left_ms = expires_at.zip(sent).map(|(expires, sent)| expires.0.checked_sub(sent.0));
        let Some(left_ms) = left_ms.unwrap_or(Some(ROUTED_START_MS)) else { return };
        let grant = match &lease {
            Some(lease) => Grant::new(lease, &queue_id),
            None => None,
        };
        let held = match &self.state {
            State::Playing(playing) if playing.grant.queue_id == queue_id => Some(playing.grant.clone()),
            State::Starting(starting) if starting.grant.queue_id == queue_id => Some(starting.grant.clone()),
            _ => None,
        };
        let current = match &self.state {
            State::Starting(starting) => starting.grant.granted_at,
            State::Playing(playing) => playing.grant.granted_at,
            _ => None,
        };
        if grant.as_ref().is_some_and(|grant| grant.granted_at.is_some() && grant.granted_at < current) {
            // A newer grant completed it already. Segno knows that of a takeover (§7.9.7), but not of another start.
            if action != Action::Takeover {
                match &mut self.state {
                    State::Starting(starting) => starting.confirm.push((id, None)),
                    State::Playing(playing) => playing.confirm.push_back((id, None)),
                    State::Following | State::Leaving(_) => {}
                }
                self.go_on(now, out);
            }
            return;
        }
        let same = match (&grant, &held) {
            (Some(grant), Some(held)) => grant.lease_id == held.lease_id,
            (None, Some(_)) => true,
            _ => false,
        };
        let index = args.index.unwrap_or(0);
        let ms = args.position_ms.unwrap_or(0);
        let what = match action {
            Action::Play if same => {
                if let State::Playing(playing) = &mut self.state {
                    playing.confirm.push_back((id, None));
                    return self.go_on(now, out);
                }
                // Still starting: this press is the one to answer now.
                None
            }
            Action::Pause => Some(Do::Pause),
            Action::Next => Some(Do::Next),
            Action::Previous => Some(Do::Previous),
            Action::Seek => Some(Do::Seek(ms)),
            Action::Jump => Some(Do::Jump { index, song_id: args.song_id, ms }),
            _ => None,
        };
        if let Some(what) = what {
            if held.is_some() || matches!(self.state, State::Leaving(_)) {
                self.act(now, Deed { what, command: Some(id), of: None }, out);
            }
            return;
        }
        let Some(grant) = grant.or(held) else { return };
        let begin = match (action, playback) {
            (Action::Load | Action::Switch, _) => Begin::At { index, ms },
            (Action::Takeover, Some(there)) => {
                Begin::Moving { index: there.current_index, ms: there.position_ms, at: now }
            }
            (Action::Play | Action::Takeover, _) => Begin::Queue,
            _ => return,
        };
        let takeover = action == Action::Takeover;
        let why = match from {
            Some(sender) if self.is_own(&sender.device_id) => Why::Pressed,
            from if takeover => Why::PlayOn { from },
            from => Why::Asked { from },
        };
        let routed = Routed { command: id, takeover };
        let left_ms = left_ms.min(ROUTED_START_MS).saturating_sub(MARGIN_MS);
        self.overtook = None;
        self.begin(now, grant, (Some(routed), why), begin, after(now, left_ms), out);
    }

    /// Whether a command is about a lease known here, or brings its own.
    pub fn knows(&self, command: &QueueCommand) -> bool {
        let grant = match &self.state {
            State::Following => return command.lease.is_some(),
            State::Starting(starting) => &starting.grant,
            State::Playing(playing) => &playing.grant,
            State::Leaving(leaving) => &leaving.grant,
        };
        let meant = match (&command.action, &command.args.lease_id) {
            (Action::Stop, Some(lease_id)) => *lease_id == grant.lease_id,
            _ => command.queue_id == grant.queue_id,
        };
        command.lease.is_some() || meant
    }

    /// Ends playing only when the lease held here is meant (REQ-PLY-06).
    fn stopped(
        &mut self,
        now: Steady,
        queue_id: &str,
        lease_id: Option<&str>,
        sent: Option<Time>,
        out: &mut Effects,
    ) {
        let grant = match &self.state {
            State::Following => return,
            State::Starting(starting) => &starting.grant,
            State::Playing(playing) => &playing.grant,
            State::Leaving(leaving) => &leaving.grant,
        };
        let meant = match lease_id {
            Some(id) => id == grant.lease_id,
            None => queue_id == grant.queue_id && sent > grant.granted_at,
        };
        if meant {
            self.ended_by_segno(now);
            let unwanted = if let State::Leaving(leaving) = &mut self.state {
                // Another device took over before the pause was there. It has to be silent too.
                let pressed = leaving.pressed.filter(|at| now.since(*at) < PRESS_MS);
                out.extend(pressed.map(|_| Effect::Press(Press::Pause, None)));
                leaving.unwanted.take()
            } else {
                None
            };
            self.end(out);
            if let Some((grant, place)) = unwanted {
                self.unwanted(now, grant, place, out);
            }
        }
    }

    /// Segno credits the time since the last write by itself, unless the lease had run out (§7.9.13).
    fn ended_by_segno(&mut self, now: Steady) {
        if let State::Playing(playing) = &self.state
            && now.since(playing.renewed) < playing.grant.life_ms
        {
            self.plays.credited(now, playing.grant.renew_ms + 2_000);
        }
    }

    /// Silent, and nothing more to tell.
    fn end(&mut self, out: &mut Effects) {
        if self.plays() {
            out.push(Effect::Sound(Sound::Stop));
        }
        self.give_up_presses(out);
        self.state = State::Following;
        out.push(Effect::ShowPlace);
    }

    /// Refuses a routed start. This write alone does not confirm it (§7.9.9).
    fn refuse(&mut self, grant: Grant, command: String, reason: &'static str, out: &mut Effects) {
        let call = self.new_call();
        let command = Some((command, Some(reason)));
        let body = Body::Heartbeat { ms: 0 };
        let Grant { queue_id, lease_id, .. } = grant;
        out.push(Effect::Write { call, write: Write { queue_id, lease_id, if_match: None, body, command } });
        self.end(out);
    }

    /// A start that comes to nothing.
    fn give_up(&mut self, now: Steady, reason: &'static str, notice: Option<Notice>, out: &mut Effects) {
        let State::Starting(starting) = &mut self.state else { return };
        if let Some(routed) = starting.routed.take() {
            let grant = starting.grant.clone();
            out.push(Effect::Sound(Sound::Stop));
            return self.refuse(grant, routed.command, reason, out);
        }
        out.extend(notice.map(Effect::Notify));
        self.pause_start(now, None, out);
    }

    /// Paused before there was any sound. The start had come, so its sender hears nothing of a fault, and neither do those
    /// whose starts it took the place of.
    fn pause_start(&mut self, now: Steady, command: Option<String>, out: &mut Effects) {
        self.give_up_presses(out);
        let mut commands = self.state.open_commands();
        commands.extend(command.map(|id| (id, None)));
        let State::Starting(starting) = std::mem::take(&mut self.state) else { return };
        let Starting { grant, step, begin, .. } = *starting;
        out.push(Effect::Sound(Sound::Stop));
        let place = if let Begin::With(place) = begin { Some(place) } else { None };
        let body = step.map_or(Body::Paused(place), |loaded| loaded.paused());
        self.leave(now, grant, [body], commands, None, out);
    }

    // ---- What the user and other devices do

    /// A press that this computer carries out itself, and then says what became of it. `false` when it is one for Segno.
    pub fn press(&mut self, now: Steady, of: PressId, press: &Press, out: &mut Effects) -> bool {
        if !self.plays() {
            return false;
        }
        let what = match press {
            Press::Pause => Do::Pause,
            Press::Next => Do::Next,
            Press::Previous => Do::Previous,
            Press::Seek { position_ms } => Do::Seek(*position_ms),
            Press::Jump { index, song_id } => {
                Do::Jump { index: *index, song_id: Some(song_id.clone()), ms: 0 }
            }
            _ => return false,
        };
        // Whoever started it, now somebody here wants to hear it.
        match &mut self.state {
            _ if what == Do::Pause => {}
            State::Starting(starting) => starting.why = Why::Pressed,
            State::Playing(playing) => playing.why = Why::Pressed,
            State::Leaving(_) | State::Following => {}
        }
        self.act(now, Deed { what, command: None, of: Some(of) }, out);
        true
    }

    /// Silent here, whoever wanted the music here. No other device is stopped with it, so a takeover is refused: the
    /// device that plays goes on.
    pub fn pause_only_here(&mut self, now: Steady, out: &mut Effects) {
        match &self.state {
            State::Starting(starting) if starting.routed.as_ref().is_some_and(|routed| routed.takeover) => {
                self.give_up(now, "cannot_play", None, out);
            }
            State::Starting(_) => self.pause_start(now, None, out),
            State::Playing(playing) if playing.unchecked => self.fall_silent(now, "cannot_play", out),
            State::Playing(_) => self.pause(now, None, Sound::Stop, out),
            // A Pause just before may still fade out, also when Segno has answered it.
            State::Leaving(_) | State::Following => out.push(Effect::Sound(Sound::Stop)),
        }
    }

    /// A routed start that is not wanted here. Its sender hears that, and nothing plays.
    pub fn refuse_start(&mut self, now: Steady, out: &mut Effects) {
        self.give_up(now, "cannot_play", None, out);
    }

    /// Pause while the last one is still on its way to Segno. That one does it, unless Segno refuses it.
    pub fn pauses_already(&mut self, now: Steady) -> bool {
        let State::Leaving(leaving) = &mut self.state else { return false };
        leaving.pressed = Some(now);
        true
    }

    /// Something was pressed after the pause that is to play. Should the pause come too late, it stops no other device.
    pub fn forget_pause(&mut self) {
        if let State::Leaving(leaving) = &mut self.state {
            leaving.pressed = None;
        }
    }

    fn act(&mut self, now: Steady, deed: Deed, out: &mut Effects) {
        match &mut self.state {
            State::Following => {}
            State::Leaving(leaving) => {
                // Nothing plays any more, so only a pause is done.
                let error = (deed.what != Do::Pause).then_some("cannot_play");
                if leaving.flying.is_none() && leaving.commands.is_empty() {
                    leaving.commands.extend(deed.command.map(|id| (id, error)));
                    leaving.retry_at = now;
                    self.go_on(now, out);
                } else if let (Do::Pause, Some(id)) = (&deed.what, deed.command) {
                    leaving.confirm_too(id);
                }
            }
            State::Starting(starting) => match (&deed.what, &deed.command) {
                (Do::Pause, command) if !starting.routed.as_ref().is_some_and(|routed| routed.takeover) => {
                    let command = command.clone();
                    out.extend(over(deed.of, Outcome::Done));
                    self.pause_start(now, command, out);
                }
                // Any write with the lease of a takeover but its refusal would complete it (architecture 4.2, rule 8).
                (_, Some(_)) => starting.kept.push(deed),
                (Do::Pause, None) => {
                    // It cancels the takeover, and its sender hears nothing of a fault (§7.9.7).
                    out.push(Effect::Press(Press::Pause, deed.of));
                    self.end(out);
                }
                (_, None) if starting.step.is_err() => starting.kept.push(deed),
                (_, None) => self.change_start(now, &deed, out),
            },
            State::Playing(playing) if playing.told.is_none() && deed.command.is_some() => {
                playing.kept.push(deed)
            }
            State::Playing(_) => self.do_here(now, deed, out),
        }
    }

    /// The start goes on with another place.
    fn change_start(&mut self, now: Steady, deed: &Deed, out: &mut Effects) {
        let State::Starting(starting) = &mut self.state else { return };
        let Ok(loaded) = &starting.step else { return };
        let place = Place { index: loaded.index, song_id: String::new(), ms: loaded.ms };
        if let Some((index, ms, cause)) = target(&loaded.list, &place, &deed.what) {
            // The song still starts for the reason it had.
            let cause = if matches!(deed.what, Do::Seek(_)) { loaded.cause } else { cause };
            let (list, read) = (loaded.list.clone(), (loaded.version, loaded.played_at));
            self.load(now, list, read, (index, ms, cause), out);
            out.extend(over(deed.of, Outcome::Done));
        } else {
            leads_nowhere(&deed.what, deed.of, out);
        }
    }

    fn do_here(&mut self, now: Steady, deed: Deed, out: &mut Effects) {
        if let State::Playing(playing) = &mut self.state {
            // The later press counts.
            if let Some(Deed { command, of, .. }) = playing.jump.take() {
                playing.confirm.extend(command.map(|id| (id, Some("superseded"))));
                out.extend(over(of, Outcome::GivenUp));
            }
            if matches!(deed.what, Do::Jump { .. }) && !playing.can_jump(now, &deed) {
                playing.jump = Some(deed);
                return self.read_again(now, out);
            }
        }
        self.do_now(now, deed, out);
    }

    /// The jump that waited for a read. `is_last`: it waits for no other.
    fn jump_at_last(&mut self, now: Steady, is_last: bool, out: &mut Effects) {
        let State::Playing(playing) = &mut self.state else { return };
        let Some(jump) = playing.jump.take() else { return };
        if is_last && !playing.can_jump(now, &jump) {
            // Nobody knows which song it means (architecture 4.2, rule 8). With `cannot_play` Segno would pause what plays (§7.9.9).
            match jump.command {
                Some(command) => playing.confirm.push_back((command, Some("song_unavailable"))),
                None => leads_nowhere(&jump.what, jump.of, out),
            }
        } else if is_last || !playing.read_again || playing.can_jump(now, &jump) {
            self.do_now(now, jump, out);
        } else {
            playing.jump = Some(jump);
        }
    }

    fn do_now(&mut self, now: Steady, Deed { what, command, of }: Deed, out: &mut Effects) {
        let start = self.new_start();
        let State::Playing(playing) = &mut self.state else { return };
        let here = playing.here(now);
        if what == Do::Pause {
            out.extend(over(of, Outcome::Done));
            let is_own = command.is_none();
            self.pause(now, command, Sound::FadeOut, out);
            if is_own {
                self.pauses_already(now);
            }
            return;
        }
        playing.pressed |= command.is_none();
        let there = target(&playing.list, &here, &what);
        out.extend(there.and_then(|_| over(of, Outcome::Done)));
        match (there, &what) {
            (Some((_, ms, _)), Do::Seek(_)) => {
                playing.set_place(now, ms);
                (playing.moved, playing.loading) = (now, true);
                playing.seek = Some(command);
                out.extend([Effect::Sound(Sound::Seek { ms }), Effect::ShowPlace]);
            }
            (Some((index, ms, cause)), _) => {
                playing.turn_to(now, index, start, ms, cause, command);
                self.sound(ms, out);
            }
            (None, _) => match command {
                Some(command) => playing.confirm.push_back((command, Some("song_unavailable"))),
                None => leads_nowhere(&what, of, out),
            },
        }
        self.go_on(now, out);
    }

    /// Loads what `Playing` is at now, with the song after it.
    fn sound(&mut self, at_ms: u64, out: &mut Effects) {
        let next = self.new_start();
        let State::Playing(playing) = &mut self.state else { return };
        let current = cue(&playing.list, playing.index, playing.start);
        let following = playing.list.following(playing.index).map(|index| cue(&playing.list, index, next));
        playing.gain = current.gain;
        playing.prepared = vec![(next, following.as_ref().map(Cue::prepared))];
        let next = following;
        let why = if playing.told.is_none() { playing.why.clone() } else { Why::GoesOn };
        out.extend([
            Effect::Sound(Sound::Load { current, next, at_ms, fades_in: false, why }),
            Effect::ShowPlace,
        ]);
    }

    /// Tells the player what comes next when that changed. What it has read ahead is not thrown away for nothing.
    fn prepare(&mut self, out: &mut Effects) {
        let start = self.new_start();
        let State::Playing(playing) = &mut self.state else { return };
        let next = playing.list.following(playing.index).map(|index| cue(&playing.list, index, start));
        let prepared = next.as_ref().map(Cue::prepared);
        if playing.prepared.last().is_some_and(|(_, last)| *last == prepared) {
            return;
        }
        playing.prepared.push((start, prepared));
        out.push(Effect::Sound(Sound::SetNext(next)));
    }

    /// `silence`: `Stop`, or `FadeOut` when somebody pressed Pause. Segno gets the place of now either way.
    fn pause(&mut self, now: Steady, command: Option<String>, silence: Sound, out: &mut Effects) {
        self.give_up_presses(out);
        let mut commands = self.state.open_commands();
        commands.extend(command.map(|id| (id, None)));
        let State::Playing(playing) = std::mem::take(&mut self.state) else { return };
        out.push(Effect::Sound(silence));
        let here = playing.here(now);
        let body = match playing.untold() {
            Some(cause) => Body::Track { place: here, cause, playing: false },
            None => Body::Paused(Some(here)),
        };
        let told = playing.told.map(|told| told.song_id);
        self.leave(now, playing.grant, [body], commands, told, out);
        self.is_known(playing.version);
    }

    /// The music ends here by itself. A routed start that Segno has not confirmed yet is refused with `why`: a pause would
    /// confirm a takeover, and nothing would play anywhere.
    fn fall_silent(&mut self, now: Steady, why: &'static str, out: &mut Effects) {
        match &self.state {
            State::Playing(playing) if playing.deadline.is_some() => self.not_confirmed(now, why, out),
            _ => self.pause(now, None, Sound::Stop, out),
        }
    }

    /// A routed start sounded, but Segno has not confirmed it, and another device may play. Only a refusal cannot
    /// confirm a takeover by itself (§7.9.9). When it gets through all the same, the start had arrived and the lease is
    /// ours to end.
    fn not_confirmed(&mut self, now: Steady, why: &'static str, out: &mut Effects) {
        self.give_up_presses(out);
        let State::Playing(playing) = std::mem::take(&mut self.state) else { return };
        out.push(Effect::Sound(Sound::Stop));
        let here = playing.here(now);
        let refused = playing.start_command.map(|id| (id, Some(why)));
        let bodies = [Body::Heartbeat { ms: here.ms }, Body::Paused(Some(here))];
        self.leave(now, playing.grant, bodies, refused, None, out);
        self.is_known(playing.version);
    }

    /// The computer slept or stood still. Nothing plays by itself after that (REQ-DSK-06).
    pub fn slept(&mut self, now: Steady, out: &mut Effects) {
        if let State::Playing(playing) = &mut self.state {
            // The music stood still too: the player's last report counts, not the clock.
            let heard_until = now.min(after(playing.moved, REPORT_MS));
            playing.place.position_ms = playing.place.position(heard_until);
            playing.place.at = now;
        }
        match &self.state {
            State::Starting(_) => self.give_up(now, "cannot_play", None, out),
            State::Playing(_) => self.fall_silent(now, "cannot_play", out),
            State::Leaving(_) | State::Following => self.empty(out),
        }
        if let State::Leaving(leaving) = &mut self.state {
            leaving.no_longer_finished();
        }
    }

    /// Quit, suspend and sign-out: silent at once, and Segno gets the place.
    pub fn let_go(&mut self, now: Steady, out: &mut Effects) {
        self.slept(now, out);
        self.hurry(now, out);
    }

    /// Something waits for Segno's answer, or it can be reached again.
    pub fn hurry(&mut self, now: Steady, out: &mut Effects) {
        match &mut self.state {
            State::Leaving(leaving) => leaving.retry_at = now,
            State::Playing(playing) => {
                playing.retry_at = now;
                playing.tries = 0;
            }
            _ => {}
        }
        self.go_on(now, out);
    }

    /// The push channel is back, or a live view shows another player: a heartbeat tells whether the lease is still ours.
    pub fn check(&mut self, now: Steady, out: &mut Effects) {
        if let State::Playing(playing) = &mut self.state {
            playing.heartbeat_at = now;
        }
        self.hurry(now, out);
    }

    // ---- The player

    pub fn heard(&mut self, now: Steady, event: &player::Event, out: &mut Effects) {
        use player::Event::{Advanced, Busy, Ended, Failed, NextIs, Place as At, Sounding, Waiting};
        match *event {
            Sounding(start) => self.sounding(now, start, out),
            At { start, ms } => {
                if let State::Playing(playing) = &mut self.state
                    && playing.start == start
                {
                    if ms != playing.place.position_ms {
                        (playing.moved, playing.loading, playing.unheard) = (now, false, None);
                        playing.place.running = true;
                    }
                    self.plays.at(now, start, ms);
                    // Small differences come from the way here, not from the player.
                    if playing.place.position(now).abs_diff(ms) > 250 {
                        out.push(Effect::ShowPlace);
                    }
                    playing.set_place(now, ms);
                }
            }
            Waiting(start) => {
                // Not a fault of the sound output: it has as long as a start.
                if let State::Playing(playing) = &mut self.state
                    && playing.start == start
                    && playing.place.running
                {
                    playing.set_place(
                        now,
                        playing.place.position(now).min(playing.place.position_ms + REPORT_MS),
                    );
                    playing.place.running = false;
                    (playing.moved, playing.loading) = (now, true);
                    out.push(Effect::ShowPlace);
                }
            }
            NextIs(next) => {
                if let State::Playing(playing) = &mut self.state
                    && let Some(place) = playing.prepared.iter().position(|(start, _)| Some(*start) == next)
                {
                    playing.prepared.drain(..place);
                }
            }
            Advanced { from, to } => self.advanced(now, from, to, out),
            Ended(start) => {
                let State::Playing(playing) = &self.state else { return };
                if playing.start == start {
                    self.over(now, out);
                }
            }
            // Nobody here is told: they hear what the player is busy with (REQ-PLY-16).
            Busy(start) => match &mut self.state {
                State::Starting(starting) if starting.step.as_ref().is_ok_and(|it| it.start == start) => {
                    self.give_up(now, "cannot_play", None, out);
                }
                State::Playing(playing) if playing.start == start => {
                    playing.place.running = false;
                    self.fall_silent(now, "cannot_play", out);
                }
                _ => {}
            },
            Failed { start, ms, reason } => {
                if reason == player::Reason::Unplayable && self.skip(now, start, ms, out) {
                    return;
                }
                let notice = Notice::PlaybackFailed(reason);
                let why = if reason == player::Reason::NoOutput { "cannot_play" } else { "song_unavailable" };
                match &mut self.state {
                    State::Starting(starting) if starting.step.as_ref().is_ok_and(|it| it.start == start) => {
                        self.give_up(now, why, Some(notice), out);
                    }
                    State::Playing(playing) if playing.start == start => {
                        playing.set_place(now, ms);
                        playing.place.running = false;
                        out.push(Effect::Notify(notice));
                        self.fall_silent(now, why, out);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Goes on after a song that is damaged (REQ-SND-07). `false` when there is nothing to go on with, or when too many
    /// failed one after the other: then it is not the songs.
    fn skip(&mut self, now: Steady, start: StartId, ms: u64, out: &mut Effects) -> bool {
        let is_over = match &self.state {
            State::Starting(starting) => {
                starting.step.as_ref().is_ok_and(|it| it.start == start && it.list.is_over_at_once(it.index))
            }
            State::Playing(playing) => playing.start == start && playing.list.is_over_at_once(playing.index),
            _ => false,
        };
        if is_over {
            // One that was heard has played to its end. Any other may be damaged, and Repeat would try it for ever.
            let failed = match &self.state {
                State::Starting(starting) => starting.failed + 1,
                State::Playing(playing) => playing.unheard.map_or(0, |_| playing.failed + 1),
                _ => 0,
            };
            if failed >= TOO_MANY {
                return false;
            }
            self.sounding(now, start, out);
            self.over(now, out);
            if let State::Playing(playing) = &mut self.state {
                playing.failed = failed;
            }
            return true;
        }
        match &mut self.state {
            State::Starting(starting) => {
                let Ok(loaded) = &mut starting.step else { return false };
                if loaded.start != start {
                    return false;
                }
                let (list, index) = (loaded.list.clone(), loaded.index);
                starting.failed += 1;
                let next = list.next(index).filter(|next| *next != index && starting.failed < TOO_MANY);
                let Some(next) = next else { return false };
                out.push(Effect::Notify(Notice::Skipped { title: list.title(index).to_owned() }));
                let read = (loaded.version, loaded.played_at);
                self.load(now, list, read, (next, 0, Cause::Auto), out);
                true
            }
            State::Playing(playing) if playing.start == start => {
                let index = playing.index;
                playing.failed += 1;
                let failed = playing.failed;
                // By Previous it goes on to the one before, or nobody would get past this one.
                let back = playing.unheard == Some(Cause::Previous);
                let before = playing.list.previous(index).filter(|_| back);
                let next = before.or_else(|| playing.list.next(index));
                // The end of the queue would confirm a takeover as well, see `fall_silent`.
                let is_unconfirmed = next.is_none() && playing.deadline.is_some();
                if failed >= TOO_MANY || next == Some(index) || is_unconfirmed {
                    return false;
                }
                let title = playing.list.title(index).to_owned();
                out.push(Effect::Notify(Notice::Skipped { title }));
                let Some(next) = next else {
                    playing.set_place(now, ms);
                    // Whatever is repeated: it would be this one again.
                    self.finish(now, out);
                    return true;
                };
                let cause = match playing.unheard {
                    Some(Cause::Previous) if before.is_none() => Cause::Auto,
                    Some(Cause::Repeat) | None => Cause::Auto,
                    Some(cause) => cause,
                };
                // Segno need not know of a start that nobody heard, but gets the answer to its command.
                let waiting = playing.todo.iter().position(|started| started.start == start);
                let unheard =
                    waiting.filter(|_| playing.unheard.is_some()).and_then(|at| playing.todo.remove(at));
                let command = unheard.and_then(|started| started.command);
                let start = self.new_start();
                let State::Playing(playing) = &mut self.state else { return true };
                playing.turn_to(now, next, start, 0, cause, command);
                playing.failed = failed;
                self.sound(0, out);
                self.go_on(now, out);
                true
            }
            _ => false,
        }
    }

    fn sounding(&mut self, now: Steady, start: StartId, out: &mut Effects) {
        match &mut self.state {
            State::Starting(starting) if starting.step.as_ref().is_ok_and(|loaded| loaded.start == start) => {
            }
            State::Playing(playing) if playing.start == start => {
                (playing.moved, playing.loading, playing.unheard) = (now, false, None);
                let ms = playing.place.position_ms;
                playing.set_place(now, ms);
                playing.place.running = true;
                out.push(Effect::ShowPlace);
                return;
            }
            _ => return,
        }
        let State::Starting(starting) = std::mem::take(&mut self.state) else { return };
        let Starting { grant, routed, why, deadline, step, kept, confirm, failed, .. } = *starting;
        let Ok(loaded) = step else { return };
        let Loaded { list, version, played_at, index, ms, next, cause, gain, .. } = loaded;
        let song_id = list.song_id(index).unwrap_or_default().to_owned();
        let place = Anchor { position_ms: ms, at: now, running: true, duration_ms: list.duration_ms(index) };
        let unchecked = routed.as_ref().is_some_and(|routed| routed.takeover);
        let command = routed.map(|routed| routed.command);
        let deadline = command.is_some().then(|| after(deadline, 2 * MARGIN_MS));
        self.state = State::Playing(Box::new(Playing {
            grant,
            index,
            start,
            place,
            moved: now,
            loading: false,
            prepared: next.into_iter().map(|(start, next)| (start, Some(next))).collect(),
            gain,
            list,
            version,
            played_at,
            told: None,
            why,
            unchecked,
            deadline,
            start_command: command.clone(),
            todo: VecDeque::from([Started { index, song_id, start, cause, command }]),
            seek: None,
            confirm: confirm.into(),
            flying: None,
            doubt: None,
            reading: None,
            read_again: false,
            jump: None,
            tries: 0,
            retry_at: now,
            heartbeat_at: now,
            renewed: now,
            pressed: false,
            kept,
            failed,
            unheard: None,
        }));
        out.push(Effect::ShowPlace);
        self.go_on(now, out);
    }

    fn advanced(&mut self, now: Steady, from: StartId, to: StartId, out: &mut Effects) {
        let State::Playing(playing) = &mut self.state else { return };
        if playing.start != from {
            return;
        }
        let right = playing.list.following(playing.index);
        let cause = if right == Some(playing.index) { Cause::Repeat } else { Cause::Auto };
        let went_to = playing.prepared.drain(..).find(|(start, _)| *start == to).and_then(|(_, next)| next);
        match right.zip(went_to) {
            Some((index, next)) if playing.list.song_id(index) == Some(&next.song_id) => {
                playing.turn_to(now, index, to, 0, cause, None);
                playing.gain = next.gain;
                out.push(Effect::ShowPlace);
                self.prepare(out);
                self.go_on(now, out);
            }
            // The list changed at the last moment.
            _ => self.over(now, out),
        }
    }

    /// The song ran to its end and the right one does not follow by itself.
    fn over(&mut self, now: Steady, out: &mut Effects) {
        let start = self.new_start();
        let State::Playing(playing) = &mut self.state else { return };
        if let Some(index) = playing.list.following(playing.index) {
            let cause = if index == playing.index { Cause::Repeat } else { Cause::Auto };
            playing.turn_to(now, index, start, 0, cause, None);
            self.sound(0, out);
            return self.go_on(now, out);
        }
        self.finish(now, out);
    }

    /// The queue is at its end.
    fn finish(&mut self, now: Steady, out: &mut Effects) {
        self.give_up_presses(out);
        let State::Playing(playing) = std::mem::take(&mut self.state) else { return };
        out.push(Effect::Sound(Sound::Stop));
        let ms = playing.list.duration_ms(playing.index).max(playing.place.position_ms);
        let place = Place { ms, ..playing.here(now) };
        let track = |cause| Body::Track { place: place.clone(), cause, playing: true };
        let bodies = playing.untold().map(track).into_iter().chain([Body::Finished(place.clone())]);
        let told = playing.told.map(|told| told.song_id);
        self.leave(now, playing.grant, bodies, None, told, out);
        self.is_known(playing.version);
    }

    // ---- Answers

    pub fn read(
        &mut self,
        now: Steady,
        call: CallId,
        answer: Result<QueueWithSongs, ReadFailure>,
        out: &mut Effects,
    ) {
        match &mut self.state {
            State::Starting(starting) if starting.step.as_ref().is_err_and(|awaited| *awaited == call) => {
                match answer {
                    Ok(queue) => self.start_with(now, &queue, out),
                    Err(ReadFailure::Gone) => {
                        self.give_up(now, "song_unavailable", Some(Notice::QueueChanged), out)
                    }
                    Err(ReadFailure::NoAnswer) => {
                        self.give_up(now, "cannot_play", Some(Notice::SegnoDidNotAnswer), out);
                    }
                }
            }
            State::Playing(playing) if playing.reading.is_some_and(|(awaited, _)| awaited == call) => {
                playing.reading = None;
                match answer {
                    Ok(queue) => {
                        playing.tries = 0;
                        self.take(now, &queue.queue, Some(List::new(&queue)), out);
                        self.jump_at_last(now, false, out);
                    }
                    Err(ReadFailure::NoAnswer) => {
                        playing.not_read(now);
                        self.jump_at_last(now, true, out);
                    }
                    Err(ReadFailure::Gone) => return self.end(out),
                }
                self.go_on(now, out);
            }
            _ => {}
        }
    }

    fn start_with(&mut self, now: Steady, answer: &QueueWithSongs, out: &mut Effects) {
        let State::Starting(starting) = &mut self.state else { return };
        let list = List::new(answer);
        let queue = &answer.queue;
        let (index, ms) = match &starting.begin {
            Begin::Queue => (queue.current_index, queue.position_ms),
            Begin::With(place) => match list.nearest(&place.song_id, place.index) {
                Some(index) => (index, place.ms),
                None => (queue.current_index, queue.position_ms),
            },
            Begin::At { index, ms } => (*index, *ms),
            Begin::Moving { index, ms, at } => {
                let (ms, duration) = (ms + now.since(*at), list.duration_ms(*index));
                // The song ended on the way here.
                let over = duration > 0 && ms >= duration;
                list.following(*index).filter(|_| over).map_or((*index, ms), |next| (next, 0))
            }
        };
        let Some(there) = list.from(index) else {
            return self.give_up(now, "song_unavailable", Some(Notice::NothingToPlay), out);
        };
        let own: Vec<_> = starting.kept.extract_if(.., |deed| deed.command.is_none()).collect();
        // At the end of a song there is nothing left to start with.
        let duration = list.duration_ms(there);
        let ms = if there != index || (duration > 0 && ms >= duration) { 0 } else { ms };
        let cause = if there == index { Cause::Resume } else { Cause::Auto };
        let mut place = (there, ms, cause);
        for Deed { what, of, .. } in own {
            let here = Place { index: place.0, song_id: String::new(), ms: place.1 };
            let there = target(&list, &here, &what);
            out.extend(over(of, if there.is_some() { Outcome::Done } else { Outcome::GivenUp }));
            place = there.unwrap_or(place);
        }
        let read = (queue.version, queue.played_at);
        self.load(now, list, read, place, out);
    }

    fn load(
        &mut self,
        now: Steady,
        list: List,
        (version, played_at): (u64, Option<Time>),
        (index, ms, cause): (usize, u64, Cause),
        out: &mut Effects,
    ) {
        let (start, next) = (self.new_start(), self.new_start());
        let takes_over = self.takes_over(now);
        let State::Starting(starting) = &mut self.state else { return };
        let takes_over = takes_over || starting.routed.as_ref().is_some_and(|routed| routed.takeover);
        if starting.routed.is_none() {
            starting.deadline = starting.deadline.max(after(now, START_MS / 2));
        }
        let why = starting.why.clone();
        let duration = list.duration_ms(index);
        let ms = if duration > 0 { ms.min(duration.saturating_sub(END_MS)) } else { ms };
        let following = list.following(index);
        let current = cue(&list, index, start);
        let next_cue = following.map(|index| cue(&list, index, next));
        let next = next_cue.as_ref().map(|cue| (next, cue.prepared()));
        let gain = current.gain;
        starting.step = Ok(Loaded { list, version, played_at, index, start, ms, next, cause, gain });
        // Only where the music goes on after silence. A song from its beginning sounds as it is (REQ-SND-02).
        let fades_in = cause == Cause::Resume && ms > 0 && !takes_over;
        out.extend([
            Effect::Sound(Sound::Load { current, next: next_cue, at_ms: ms, fades_in, why }),
            Effect::ShowPlace,
        ]);
    }

    pub fn written(
        &mut self,
        now: Steady,
        call: CallId,
        answer: Result<Queue, WriteFailure>,
        out: &mut Effects,
    ) {
        if matches!(answer, Err(WriteFailure::Lost | WriteFailure::Conflict(_))) {
            self.plays.refused(call);
        } else if answer.is_ok() {
            // Whatever plays by now: the DJ's command may be faster than the answer about the end of the queue.
            self.plays.confirmed(call);
        }
        match &mut self.state {
            State::Playing(playing) if playing.flying.as_ref().is_some_and(|(id, ..)| *id == call) => {
                let Some((_, sent, until)) = playing.flying.take() else { return };
                match answer {
                    Ok(queue) => {
                        playing.renewed = Steady(until.0 - WRITE_MS);
                        playing.arrived(now, sent, &queue);
                    }
                    Err(WriteFailure::NoAnswer) => playing.lost(now, sent),
                    Err(WriteFailure::Lost) => {
                        if self.overtook.take().is_some_and(|at| now.since(at) < 2 * WRITE_MS) {
                            out.push(Effect::Press(Press::Play, None));
                        }
                        return self.end(out);
                    }
                    Err(WriteFailure::Conflict(queue)) => {
                        playing.not_done(now, sent);
                        self.take(now, &queue, None, out);
                    }
                }
                self.after_answer(now, out);
            }
            State::Leaving(leaving) if leaving.flying.is_some_and(|(id, _)| id == call) => {
                leaving.flying = None;
                let refused = !matches!(answer, Ok(_) | Err(WriteFailure::NoAnswer));
                match answer {
                    Ok(queue) => {
                        let written = leaving.bodies.pop_front();
                        leaving.version = Some(queue.version);
                        leaving.commands.pop_front();
                        leaving.told = queue.items.get(queue.current_index).cloned();
                        leaving.renumber(&queue);
                        if let (Some(Body::Playing), Some(Body::Paused(place @ None))) =
                            (written, leaving.bodies.back_mut())
                        {
                            // Segno has counted on since then, but nothing was heard.
                            *place = leaving.told.clone().map(|song_id| Place {
                                index: queue.current_index,
                                song_id,
                                ms: queue.position_ms,
                            });
                        }
                    }
                    Err(WriteFailure::Lost) => leaving.bodies.clear(),
                    Err(WriteFailure::NoAnswer) => {
                        // Until Segno can be reached again, somebody may have pressed Play elsewhere.
                        leaving.pressed = leaving.pressed.filter(|at| *at > leaving.since);
                        leaving.retry(now);
                    }
                    Err(WriteFailure::Conflict(queue)) => leaving.compare(now, &queue, &self.device_id),
                }
                if leaving.bodies.is_empty() {
                    // Another device has taken over, and the last press was still meant to make it silent.
                    let pressed = leaving.pressed.filter(|at| refused && now.since(*at) < PRESS_MS);
                    out.extend(pressed.map(|_| Effect::Press(Press::Pause, None)));
                    let unwanted = leaving.unwanted.take();
                    self.state = State::Following;
                    out.push(Effect::ShowPlace);
                    if let Some((grant, place)) = unwanted {
                        return self.unwanted(now, grant, place, out);
                    }
                }
                self.go_on(now, out);
            }
            _ => {}
        }
    }

    /// Commands that waited for the start's confirmation.
    fn after_answer(&mut self, now: Steady, out: &mut Effects) {
        if let State::Playing(playing) = &mut self.state
            && playing.told.is_some()
        {
            playing.deadline = None;
            for deed in std::mem::take(&mut playing.kept) {
                self.act(now, deed, out);
            }
        }
        self.go_on(now, out);
    }

    /// Compares Segno's queue with what plays here (architecture §4.4). `list` comes with a read, not with a conflict.
    fn take(&mut self, now: Steady, queue: &Queue, list: Option<List>, out: &mut Effects) {
        let start = self.new_start();
        let State::Playing(playing) = &mut self.state else { return };
        let theirs = queue.items.get(queue.current_index);
        if let Some(doubt) = playing.doubt.take() {
            // Only grants and the holder's own writes move `playedAt` (§7.1).
            let arrived = queue.played_at > playing.played_at
                && queue.played_by.as_ref().is_some_and(|by| by.device_id == self.device_id)
                && queue.current_index == doubt.index
                && theirs == Some(&doubt.song_id);
            if arrived {
                self.plays.arrived(doubt.start);
                playing.is_told(doubt, queue);
            } else {
                playing.todo.push_front(doubt);
            }
            // The songs in between are over. Segno learns only what plays now.
            let current = playing.start;
            playing.todo.retain(|started| started.start == current);
        }
        playing.version = queue.version;
        let ours = playing.here(now).song_id;
        let Some(told) = &mut playing.told else {
            // The start is not confirmed yet: it is written again, with the song's place in the new list.
            match list {
                Some(list) => self.start_in(now, list, start, out),
                None => playing.read_again |= !playing.list.is_same(queue),
            }
            return;
        };
        let expired = now.since(playing.renewed) >= playing.grant.life_ms;
        if !is_playing(queue) && !expired {
            // Paused by somebody else.
            return self.end(out);
        }
        let still_told = theirs == Some(&told.song_id);
        if still_told {
            // Only its number may have changed.
            told.index = queue.current_index;
        }
        let told_plays = told.start == playing.start;
        let Some(list) = list else {
            playing.read_again |= !still_told || !playing.list.is_same(queue);
            return;
        };
        let changed = list != playing.list;
        playing.list = list;
        let list = &playing.list;
        playing.todo.retain_mut(|started| {
            let index = list.nearest(&started.song_id, started.index);
            started.index = index.unwrap_or(started.index);
            index.is_some()
        });
        if playing.list.items.is_empty() {
            return self.pause_without_place(now, out);
        }
        // Somebody chose another song while Segno could not reach us, or took this one out (architecture 4.2, rule 5).
        if !still_told && !playing.pressed {
            let there = playing.list.from(queue.current_index);
            // Where Segno's clock began to run. Nobody heard what it counted since.
            let ms = if there == Some(queue.current_index) { queue.position_ms } else { 0 };
            return self.play_instead(now, there, start, ms, out);
        }
        let index = if still_told && told_plays {
            Some(queue.current_index)
        } else {
            playing.list.nearest(&ours, playing.index)
        };
        match index {
            Some(index) => {
                playing.index = index;
                if !still_told && playing.todo.is_empty() {
                    let start = playing.start;
                    playing.todo.push_back(Started {
                        index,
                        song_id: ours,
                        start,
                        cause: Cause::Jump,
                        command: None,
                    });
                }
                if changed {
                    self.prepare(out);
                }
            }
            None => {
                let there = playing.list.from(playing.index.min(playing.list.items.len() - 1));
                self.play_instead(now, there, start, 0, out);
            }
        }
    }

    /// The list changed before the start was confirmed. The start stays the answer to its command.
    fn start_in(&mut self, now: Steady, list: List, start: StartId, out: &mut Effects) {
        let State::Playing(playing) = &mut self.state else { return };
        playing.list = list;
        let ours = playing.todo.back().cloned();
        if let Some(index) = ours.as_ref().and_then(|it| playing.list.nearest(&it.song_id, it.index)) {
            playing.index = index;
            let list = &playing.list;
            playing.todo.retain_mut(|started| {
                let index = list.nearest(&started.song_id, started.index);
                started.index = index.unwrap_or(started.index);
                index.is_some()
            });
            return self.prepare(out);
        }
        let command = playing.todo.drain(..).find_map(|started| started.command);
        let last = playing.list.items.len().saturating_sub(1);
        match playing.list.from(playing.index.min(last)) {
            Some(index) => {
                playing.turn_to(now, index, start, 0, Cause::Resume, command);
                self.sound(0, out);
            }
            None => self.not_confirmed(now, "cannot_play", out),
        }
    }

    /// The song that plays is no longer the right one.
    fn play_instead(
        &mut self,
        now: Steady,
        there: Option<usize>,
        start: StartId,
        ms: u64,
        out: &mut Effects,
    ) {
        let State::Playing(playing) = &mut self.state else { return };
        match there {
            Some(index) => {
                playing.turn_to(now, index, start, ms, Cause::Resume, None);
                self.sound(ms, out);
            }
            None => self.pause_without_place(now, out),
        }
    }

    fn pause_without_place(&mut self, now: Steady, out: &mut Effects) {
        self.give_up_presses(out);
        let State::Playing(playing) = std::mem::take(&mut self.state) else { return };
        out.push(Effect::Sound(Sound::Stop));
        self.leave(now, playing.grant, [Body::Paused(None)], None, None, out);
    }

    // ---- Time

    pub fn time(&mut self, now: Steady, out: &mut Effects) {
        match &mut self.state {
            State::Starting(starting) if now >= starting.deadline => {
                self.give_up(now, "cannot_play", Some(Notice::DidNotStart), out);
            }
            State::Playing(playing) => {
                if playing.deadline.is_some_and(|deadline| now >= deadline) {
                    return self.not_confirmed(now, "cannot_play", out);
                }
                if now.since(playing.moved) >= playing.longest_silence() {
                    playing.place.running = false;
                    let is_late = playing.loading;
                    let no_output = Notice::PlaybackFailed(player::Reason::NoOutput);
                    out.push(Effect::Notify(if is_late { Notice::DidNotStart } else { no_output }));
                    return self.fall_silent(now, "cannot_play", out);
                }
                if playing.flying.as_ref().is_some_and(|(.., until)| now >= *until)
                    && let Some((_, sent, _)) = playing.flying.take()
                {
                    playing.lost(now, sent);
                }
                if playing.reading.is_some_and(|(_, until)| now >= until) {
                    playing.reading = None;
                    playing.not_read(now);
                    self.jump_at_last(now, true, out);
                }
            }
            State::Leaving(leaving) => {
                if leaving.flying.is_some_and(|(_, until)| now >= until) {
                    leaving.flying = None;
                    leaving.retry(now);
                }
                if now.since(leaving.since) >= FINISHED_MS {
                    leaving.no_longer_finished();
                }
            }
            _ => {}
        }
        self.go_on(now, out);
    }

    /// Sends the next write or read, if there is one and none is on its way.
    fn go_on(&mut self, now: Steady, out: &mut Effects) {
        self.follow_plays(now);
        let call = self.new_call();
        let effect = match &mut self.state {
            State::Playing(playing) => {
                let effect = playing.next_call(now, call);
                if let (Some(Effect::Write { .. }), Some((_, sent, _))) = (&effect, &playing.flying) {
                    match sent {
                        Sent::Track(started) => {
                            self.plays.sending(now, call, started.start, Some(started.cause));
                        }
                        Sent::Seek(_) | Sent::Heartbeat(_) => {
                            self.plays.sending(now, call, playing.start, None)
                        }
                    }
                }
                effect
            }
            State::Leaving(leaving) => {
                let effect = leaving.next_call(now, call);
                let tells_start = match leaving.bodies.front() {
                    Some(Body::Track { cause, .. }) => Some(*cause),
                    _ => None,
                };
                if let (Some(_), Some(last)) = (&effect, leaving.last) {
                    self.plays.sending(now, call, last, tells_start);
                }
                effect
            }
            State::Following | State::Starting(_) => None,
        };
        out.extend(effect);
    }

    /// Follows and judges the plays, after everything that happened.
    pub fn settle(&mut self, now: Steady, out: &mut Effects) {
        self.follow_plays(now);
        let settled = matches!(self.state, State::Following);
        out.extend(self.plays.judge(now, settled).into_iter().map(Effect::Play));
    }

    fn follow_plays(&mut self, now: Steady) {
        let current = match &self.state {
            State::Playing(playing) => {
                let started = playing.todo.iter().find(|started| started.start == playing.start);
                Some(Current {
                    start: playing.start,
                    song_id: playing.list.song_id(playing.index).unwrap_or_default(),
                    queue_id: &playing.grant.queue_id,
                    lease_id: &playing.grant.lease_id,
                    duration_ms: playing.place.duration_ms,
                    renew_ms: playing.grant.renew_ms,
                    resumed: started.is_some_and(|started| started.cause == Cause::Resume),
                })
            }
            _ => None,
        };
        self.plays.follow(now, current);
    }

    pub fn ends(&mut self, now: Steady, out: &mut Effects) {
        self.follow_plays(now);
        // Whatever is still on its way may be lost. Segno drops a play that it saw after all (§9.2).
        let late = after(now, FINISHED_MS);
        out.extend(self.plays.judge(late, true).into_iter().map(Effect::Play));
    }

    fn is_known(&mut self, version: u64) {
        if let State::Leaving(leaving) = &mut self.state {
            leaving.known = Some(version);
        }
    }

    fn leave(
        &mut self,
        now: Steady,
        grant: Grant,
        bodies: impl IntoIterator<Item = Body>,
        commands: impl IntoIterator<Item = Confirmed>,
        told: Option<String>,
        out: &mut Effects,
    ) {
        let last = self.plays.playing();
        self.follow_plays(now);
        let (mut bodies, mut commands) = (Vec::from_iter(bodies), Vec::from_iter(commands));
        // The last write ends the lease, so all are answered by then. That one is no fault, if there is any such.
        commands.sort_by_key(|(_, error)| error.is_none());
        let more = commands.len().saturating_sub(bodies.len());
        bodies.splice(0..0, std::iter::repeat_n(Body::Playing, more));
        self.state = State::Leaving(Box::new(Leaving {
            grant,
            bodies: bodies.into(),
            commands: commands.into(),
            last,
            told,
            version: None,
            known: None,
            flying: None,
            tries: 0,
            retry_at: now,
            since: now,
            pressed: None,
            unwanted: None,
        }));
        out.push(Effect::ShowPlace);
        self.go_on(now, out);
    }
}

impl Loaded {
    fn paused(self) -> Body {
        let song_id = self.list.song_id(self.index).unwrap_or_default().to_owned();
        let place = Place { index: self.index, song_id, ms: self.ms };
        match self.cause {
            Cause::Resume => Body::Paused(Some(place)),
            cause => Body::Track { place, cause, playing: false },
        }
    }
}

impl Playing {
    fn here(&self, now: Steady) -> Place {
        let song_id = self.list.song_id(self.index).unwrap_or_default().to_owned();
        Place { index: self.index, song_id, ms: self.place.position(now) }
    }

    fn longest_silence(&self) -> u64 {
        if self.loading { START_MS } else { SILENT_MS }
    }

    fn set_place(&mut self, now: Steady, ms: u64) {
        (self.place.position_ms, self.place.at) = (ms, now);
    }

    fn turn_to(
        &mut self,
        now: Steady,
        index: usize,
        start: StartId,
        ms: u64,
        cause: Cause,
        command: Option<String>,
    ) {
        (self.index, self.start, self.moved, self.loading) = (index, start, now, true);
        (self.failed, self.unheard) = (0, Some(cause));
        let duration_ms = self.list.duration_ms(index);
        self.place = Anchor { position_ms: ms, at: now, running: false, duration_ms };
        // The new start says more than a seek in the old song.
        self.confirm.extend(self.seek.take().flatten().map(|id| (id, None)));
        let song_id = self.list.song_id(index).unwrap_or_default().to_owned();
        self.todo.push_back(Started { index, song_id, start, cause, command });
    }

    /// The row of the song that plays, in a list that may be older or newer than the one here.
    fn row(&self, shown: &Queue) -> Option<usize> {
        let song_id = self.list.song_id(self.index).filter(|_| shown.id == self.grant.queue_id)?;
        // Of two copies Segno's place is the right one, unless the view is from before Segno was told of this start.
        let is_told = self.told.as_ref().is_some_and(|told| told.start == self.start);
        let is_there = shown.items.get(shown.current_index).is_some_and(|id| id == song_id);
        if is_told && is_there && shown.version >= self.version {
            return Some(shown.current_index);
        }
        nearest(shown, song_id, self.index)
    }

    /// Why the song that plays started, when Segno was not told of it.
    fn untold(&self) -> Option<Cause> {
        if self.told.as_ref().is_some_and(|told| told.start == self.start) {
            return None;
        }
        let waiting = self.todo.iter().find(|started| started.start == self.start);
        // One on its way may arrive: then it must not count as a second start.
        Some(waiting.map_or(Cause::Resume, |started| started.cause))
    }

    fn has_news(&self) -> bool {
        self.wants_read() || !self.todo.is_empty() || self.seek.is_some() || !self.confirm.is_empty()
    }

    /// Whether the jump surely means a place in this list.
    fn can_jump(&self, now: Steady, jump: &Deed) -> bool {
        let is_named = matches!(jump.what, Do::Jump { song_id: Some(_), .. });
        let is_sure = is_named || (!self.wants_read() && self.reading.is_none());
        is_sure && target(&self.list, &self.here(now), &jump.what).is_some()
    }

    fn not_read(&mut self, now: Steady) {
        self.read_again = true;
        self.retry(now);
    }

    fn wants_read(&self) -> bool {
        self.doubt.is_some() || self.read_again
    }

    fn is_told(&mut self, started: Started, queue: &Queue) {
        let Started { index, song_id, start, .. } = started;
        self.told = Some(Told { index, song_id, start });
        self.played_at = queue.played_at;
        self.unchecked = false;
    }

    fn arrived(&mut self, now: Steady, sent: Sent, queue: &Queue) {
        match sent {
            Sent::Track(started) => self.is_told(started, queue),
            Sent::Seek(_) => self.played_at = queue.played_at,
            Sent::Heartbeat(_) => {}
        }
        self.version = queue.version;
        self.read_again |= !self.list.is_same(queue);
        (self.tries, self.retry_at) = (0, now);
        self.heartbeat_at = after(now, self.grant.renew_ms);
        self.pressed &= !self.todo.is_empty() || self.seek.is_some();
    }

    /// No answer: it may have arrived or not.
    fn lost(&mut self, now: Steady, sent: Sent) {
        match sent {
            Sent::Track(started) => self.doubt = Some(started),
            sent => self.not_done(now, sent),
        }
        self.retry(now);
    }

    fn not_done(&mut self, now: Steady, sent: Sent) {
        match sent {
            Sent::Track(started) => self.todo.push_front(started),
            Sent::Seek(command) => _ = self.seek.get_or_insert(command),
            Sent::Heartbeat(command) => {
                self.confirm.extend(command);
                self.heartbeat_at = now;
            }
        }
    }

    fn retry(&mut self, now: Steady) {
        self.retry_at = after(now, RETRY_MS[self.tries.min(RETRY_MS.len() - 1)]);
        self.tries += 1;
    }

    fn next_call(&mut self, now: Steady, call: CallId) -> Option<Effect> {
        if self.flying.is_some() || self.reading.is_some() || now < self.retry_at {
            return None;
        }
        let until = after(now, WRITE_MS);
        if self.wants_read() {
            self.reading = Some((call, until));
            // What changes from here on may be missing in the answer.
            self.read_again = false;
            return Some(Effect::Read { call, queue_id: self.grant.queue_id.clone() });
        }
        let ms = self.place.position(now);
        let done = |id: String| (id, None);
        let (body, command, sent) = if let Some(started) = self.todo.pop_front() {
            let ms = if started.start == self.start { ms } else { 0 };
            let place = Place { index: started.index, song_id: started.song_id.clone(), ms };
            let body = Body::Track { place, cause: started.cause, playing: true };
            (body, started.command.clone().map(done), Sent::Track(started))
        } else if let Some(command) = self.seek.take() {
            (Body::Seek { ms }, command.clone().map(done), Sent::Seek(command))
        } else if !self.confirm.is_empty() || now >= self.heartbeat_at {
            let command = self.confirm.pop_front();
            (Body::Heartbeat { ms }, command.clone(), Sent::Heartbeat(command))
        } else {
            return None;
        };
        self.flying = Some((call, sent, until));
        let write = Write {
            queue_id: self.grant.queue_id.clone(),
            lease_id: self.grant.lease_id.clone(),
            if_match: (!self.unchecked).then_some(self.version),
            body,
            command,
        };
        Some(Effect::Write { call, write })
    }
}

impl State {
    /// The commands that nobody has confirmed yet, for the start that comes next.
    fn open_commands(&mut self) -> Vec<Confirmed> {
        let (starts, kept, mut confirm): (Vec<_>, _, Vec<_>) = match self {
            Self::Following | Self::Leaving(_) => return Vec::new(),
            Self::Starting(starting) => {
                let start = starting.routed.take().map(|routed| routed.command);
                (start.into_iter().collect(), &mut starting.kept, std::mem::take(&mut starting.confirm))
            }
            Self::Playing(playing) => {
                let start = playing.start_command.take().filter(|_| playing.told.is_none());
                (start.into_iter().collect(), &mut playing.kept, playing.confirm.drain(..).collect())
            }
        };
        confirm.extend(starts.into_iter().map(|id| (id, None)));
        confirm.extend(kept.drain(..).filter_map(|deed| Some((deed.command?, Some("superseded")))));
        confirm
    }
}

impl Leaving {
    fn is_finishing(&self) -> bool {
        matches!(self.bodies.back(), Some(Body::Finished(_)))
    }

    /// Too late for the DJ. Only the place is kept.
    fn no_longer_finished(&mut self) {
        if let Some(Body::Finished(place)) = self.bodies.back().cloned() {
            self.bodies = VecDeque::from([Body::Track { place, cause: Cause::Resume, playing: false }]);
        }
    }

    fn retry(&mut self, now: Steady) {
        self.retry_at = after(now, RETRY_MS[self.tries.min(RETRY_MS.len() - 1)]);
        self.tries += 1;
        self.version = self.version.or(self.known);
    }

    /// Another pause. Once the last write is on its way there is none left that could name it.
    fn confirm_too(&mut self, id: String) {
        let is_last = self.bodies.len() <= 1;
        // What is on its way without a command would take this one's place.
        if self.flying.is_some() && (is_last || self.commands.is_empty()) {
            return;
        }
        self.commands.push_back((id, None));
        if self.commands.len() > self.bodies.len() {
            self.bodies.insert(self.bodies.len().saturating_sub(1), Body::Playing);
        }
    }

    /// Something was written since. The newer place wins; ours is written again only when nobody played or chose since.
    fn compare(&mut self, now: Steady, queue: &Queue, device_id: &str) {
        let Some(body) = self.bodies.front_mut() else { return };
        let finishing = matches!(body, Body::Finished(_));
        let theirs = queue.items.get(queue.current_index);
        let other_player = queue.played_by.as_ref().is_some_and(|by| by.device_id != device_id);
        let still_ours = queue.lease.as_ref().is_some_and(|lease| lease.device_id == device_id);
        let place = body.place();
        let is_ours = place.as_ref().is_none_or(|place| theirs == Some(&place.song_id));
        let other_song = !is_ours && theirs != self.told.as_ref();
        let done = is_ours && !is_playing(queue) && !finishing;
        if other_song && still_ours && is_playing(queue) {
            // Another device chose a song while Segno could not reach us. It would be shown as playing here.
            self.bodies = VecDeque::from([Body::Paused(None)]);
            (self.version, self.retry_at) = (Some(queue.version), now);
            return;
        }
        if other_player || other_song || done || queue.finished {
            return self.bodies.clear();
        }
        if place.is_some_and(|place| !place.renumber(queue)) {
            self.bodies = VecDeque::from([Body::Paused(None)]);
        }
        self.version = Some(queue.version);
        self.retry_at = now;
    }

    /// Another device may have changed the list since the places were noted. Segno refuses an old number.
    fn renumber(&mut self, queue: &Queue) {
        for body in &mut self.bodies {
            if body.place().is_some_and(|place| !place.renumber(queue)) {
                *body = Body::Paused(None);
            }
        }
    }

    fn next_call(&mut self, now: Steady, call: CallId) -> Option<Effect> {
        if self.flying.is_some() || now < self.retry_at {
            return None;
        }
        let body = self.bodies.front()?.clone();
        self.flying = Some((call, after(now, WRITE_MS)));
        let write = Write {
            queue_id: self.grant.queue_id.clone(),
            lease_id: self.grant.lease_id.clone(),
            if_match: self.version,
            body,
            command: self.commands.front().cloned(),
        };
        Some(Effect::Write { call, write })
    }
}

fn cue(list: &List, index: usize, start: StartId) -> Cue {
    let song_id = list.song_id(index).unwrap_or_default().to_owned();
    Cue { start, song_id, gain: list.gain(index), suffix: list.suffix(index).map(str::to_owned) }
}

impl Cue {
    fn prepared(&self) -> Prepared {
        Prepared { song_id: self.song_id.clone(), gain: self.gain }
    }
}

/// Where a deed leads from this place. `None` when it leads nowhere.
fn target(list: &List, here: &Place, what: &Do) -> Option<(usize, u64, Cause)> {
    match what {
        Do::Pause => None,
        Do::Next => list.next(here.index).map(|index| (index, 0, Cause::Next)),
        Do::Previous => {
            let previous = list.previous(here.index).filter(|_| here.ms <= RESTART_MS);
            Some((previous.unwrap_or(here.index), 0, Cause::Previous))
        }
        Do::Seek(ms) => {
            let duration = list.duration_ms(here.index);
            Some((here.index, if duration == 0 { *ms } else { *ms.min(&duration) }, Cause::Resume))
        }
        Do::Jump { index, song_id, ms } => {
            let there = list.from(*index) == Some(*index);
            let right = song_id.as_deref().is_none_or(|song| list.song_id(*index) == Some(song));
            (there && right).then_some((*index, *ms, Cause::Jump))
        }
    }
}

/// A press that cannot be carried out here.
fn leads_nowhere(what: &Do, of: Option<PressId>, out: &mut Effects) {
    let notice = match what {
        Do::Next => Notice::Refused(Code::EndOfQueue),
        Do::Jump { .. } => Notice::QueueChanged,
        Do::Pause | Do::Previous | Do::Seek(_) => return out.extend(over(of, Outcome::GivenUp)),
    };
    out.push(Effect::Notify(notice));
    out.extend(over(of, Outcome::Failed));
}

/// Nobody waits for a routed command here.
fn over(of: Option<PressId>, outcome: Outcome) -> Option<Effect> {
    of.map(|of| Effect::Over { of, outcome })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::Sender,
        machine::list::tests::answer,
        player::{Event as Heard, Reason},
    };

    const LIFE: u64 = 70_000;

    /// This computer on a simulated clock. The test plays Segno and the player.
    struct Run {
        holder: Holder,
        now: Steady,
        out: Effects,
    }

    fn grant(id: &str) -> Grant {
        let (lease_id, queue_id) = (id.into(), "q_1".into());
        Grant { lease_id, queue_id, renew_ms: 30_000, life_ms: LIFE, granted_at: Some(Time(1_000)) }
    }

    /// Segno's queue `abcd` at an index, as written by this computer.
    fn queue(index: usize, version: u64, more: serde_json::Value) -> Queue {
        let mut json = serde_json::json!({ "currentIndex": index, "version": version, "state": "playing",
            "playedAt": "2026-12-22T04:00:00Z", "playedBy": { "deviceId": "me" } });
        json.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        answer("abcd", "xxyy", json).queue
    }

    fn with_songs(queue: Queue) -> QueueWithSongs {
        let songs: String = queue.items.concat();
        QueueWithSongs { songs: answer(&songs, &"x".repeat(songs.len()), serde_json::json!({})).songs, queue }
    }

    fn none() -> serde_json::Value {
        serde_json::json!({})
    }

    fn command(action: &str, lease: Option<&str>, args: serde_json::Value) -> QueueCommand {
        let lease = lease.map(|id| {
            serde_json::json!({ "leaseId": id, "deviceId": "me", "renewMs": 30000,
                "grantedAt": "2026-12-22T04:00:00Z", "expiresAt": "2026-12-22T04:01:10Z" })
        });
        let json = serde_json::json!({ "commandId": "c_9", "queueId": "q_1", "action": action, "args": args,
            "lease": lease, "expiresAt": "2026-12-22T04:00:05Z", "playback": args.get("currentIndex").map(|_| &args) });
        serde_json::from_value(json).unwrap()
    }

    /// 04:00:00, when the commands leave Segno.
    const SENT: Option<Time> = Some(Time(1_797_912_000_000));

    impl Run {
        fn new() -> Self {
            Self { holder: Holder::new("me".into()), now: Steady(1_000_000), out: Vec::new() }
        }

        /// An own start of the queue at `index`, confirmed by Segno as version 2.
        fn playing(index: usize) -> Self {
            let mut run = Self::new();
            run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
            run.read(Ok(with_songs(queue(index, 1, none()))));
            run.sounds();
            run.written(Ok(queue(index, 2, none())));
            run.out.clear();
            run
        }

        fn wait(&mut self, ms: u64) {
            let end = self.now.0 + ms;
            while let Some(time) = self.holder.next_time(self.now).filter(|time| time.0 <= end) {
                self.now = self.now.max(time);
                self.keep_sounding();
                self.holder.time(self.now, &mut self.out);
                let next = self.holder.next_time(self.now);
                assert!(next.is_none_or(|next| next > self.now), "it would spin: {next:?} at {:?}", self.now);
            }
            self.now.0 = end;
            self.keep_sounding();
        }

        fn keep_sounding(&mut self) {
            if let State::Playing(playing) = &mut self.holder.state {
                playing.moved = self.now;
            }
        }

        fn press(&mut self, press: Press) {
            self.press_as(1, press);
        }

        fn press_as(&mut self, id: u64, press: Press) {
            assert!(self.holder.press(self.now, PressId(id), &press, &mut self.out));
        }

        /// What became of presses since the last look.
        fn outcomes(&self) -> Vec<(u64, Outcome)> {
            let outcome = |effect: &Effect| match effect {
                Effect::Over { of, outcome } => Some((of.0, *outcome)),
                _ => None,
            };
            self.out.iter().filter_map(outcome).collect()
        }

        fn waiting(&self) -> Vec<u64> {
            self.holder.presses().map(|id| id.0).collect()
        }

        fn command(&mut self, command: QueueCommand) {
            self.holder.command(self.now, command, SENT, &mut self.out);
        }

        /// Answers the last read.
        fn read(&mut self, answer: Result<QueueWithSongs, ReadFailure>) {
            let call = self.out.iter().rev().find_map(|effect| match effect {
                Effect::Read { call, .. } => Some(*call),
                _ => None,
            });
            self.out.clear();
            self.holder.read(self.now, call.expect("a read"), answer, &mut self.out);
        }

        fn last_write(&self) -> Option<(CallId, Write)> {
            self.out.iter().rev().find_map(|effect| match effect {
                Effect::Write { call, write } => Some((*call, write.clone())),
                _ => None,
            })
        }

        /// The one write since the last look.
        fn write(&self) -> Write {
            let writes = self.out.iter().filter(|effect| matches!(effect, Effect::Write { .. })).count();
            assert_eq!(writes, 1, "{:?}", self.out);
            self.last_write().unwrap().1
        }

        fn written(&mut self, answer: Result<Queue, WriteFailure>) {
            let (call, _) = self.last_write().expect("a write");
            self.out.clear();
            self.holder.written(self.now, call, answer, &mut self.out);
        }

        fn loaded(&self) -> Option<(String, Option<String>, u64, StartId)> {
            self.out.iter().rev().find_map(|effect| match effect {
                Effect::Sound(Sound::Load { current, next, at_ms, .. }) => Some((
                    current.song_id.clone(),
                    next.as_ref().map(|next| next.song_id.clone()),
                    *at_ms,
                    current.start,
                )),
                _ => None,
            })
        }

        fn sounds(&mut self) {
            let (.., start) = self.loaded().expect("a load");
            self.holder.heard(self.now, &Heard::Sounding(start), &mut self.out);
        }

        /// What the player has now.
        fn start(&self) -> StartId {
            match &self.holder.state {
                State::Playing(playing) => playing.start,
                State::Starting(starting) => starting.step.as_ref().unwrap().start,
                _ => panic!("it does not play"),
            }
        }

        fn fails(&mut self, reason: Reason) {
            let failed = Heard::Failed { start: self.start(), ms: 0, reason };
            self.holder.heard(self.now, &failed, &mut self.out);
        }

        /// Why the last load starts, and forgets it.
        fn why(&mut self) -> Option<Why> {
            let why = self.out.iter().rev().find_map(|effect| match effect {
                Effect::Sound(Sound::Load { why, .. }) => Some(why.clone()),
                _ => None,
            });
            self.out.clear();
            why
        }

        fn is_busy(&mut self) {
            self.out.clear();
            self.holder.heard(self.now, &Heard::Busy(self.start()), &mut self.out);
        }

        fn is_silenced(&self) -> bool {
            [Sound::Stop, Sound::FadeOut].map(Effect::Sound).iter().any(|silent| self.out.contains(silent))
        }

        /// The player goes on with what was prepared last.
        fn song_ends(&mut self) {
            let State::Playing(playing) = &self.holder.state else { panic!("it does not play") };
            let event = match playing.prepared.last() {
                Some((to, Some(_))) => Heard::Advanced { from: playing.start, to: *to },
                _ => Heard::Ended(playing.start),
            };
            self.holder.heard(self.now, &event, &mut self.out);
        }

        fn is_following(&self) -> bool {
            matches!(self.holder.state, State::Following)
        }
    }

    fn track(index: usize, ms: u64, cause: Cause, playing: bool) -> Body {
        Body::Track { place: place(index, ms), cause, playing }
    }

    fn place(index: usize, ms: u64) -> Place {
        Place { index, song_id: "abcd"[index..=index].into(), ms }
    }

    /// REQ-PLY-13: the song of the first of two clicked albums is taken back before it is heard.
    #[test]
    fn a_new_grant_silences_a_start() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(0, 1, none()))));
        run.out.clear();
        run.holder.granted(run.now, grant("ls_2"), None, &mut run.out);
        assert!(run.is_silenced(), "{:?}", run.out);
    }

    /// REQ-PLY-09: Segno's clock runs since the grant, but nothing was heard yet.
    #[test]
    fn an_own_start_begins_where_the_grant_put_it() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), Some(place(1, 0)), &mut run.out);
        run.now.0 += 800;
        run.read(Ok(with_songs(queue(1, 1, serde_json::json!({ "positionMsAt": 800 })))));
        let (song, _, ms, _) = run.loaded().unwrap();
        assert_eq!((song.as_str(), ms), ("b", 0));

        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), Some(place(1, 0)), &mut run.out);
        run.read(Err(ReadFailure::NoAnswer));
        assert_eq!(run.write().body, Body::Paused(Some(place(1, 0))));
    }

    /// REQ-PLY-02: a repeated pause must not replace what was chosen elsewhere meanwhile.
    #[test]
    fn a_repeated_pause_names_the_version_it_is_good_for() {
        let mut run = Run::playing(0);
        run.press(Press::Pause);
        assert_eq!(run.write().if_match, None);
        run.written(Err(WriteFailure::NoAnswer));
        run.out.clear();
        run.wait(1_000);
        assert_eq!(run.write().if_match, Some(2));
    }

    /// REQ-PLY-12: a play is kept as soon as it is over, whatever ended it.
    #[test]
    fn a_lost_lease_keeps_the_play() {
        let mut run = Run::playing(0);
        let start = match &run.holder.state {
            State::Playing(playing) => playing.start,
            _ => panic!("it does not play"),
        };
        for second in 1..150 {
            run.now.0 += 1_000;
            run.holder.heard(run.now, &Heard::Place { start, ms: second * 1_000 }, &mut run.out);
        }
        run.holder.time(run.now, &mut run.out);
        run.written(Err(WriteFailure::Lost));
        assert!(run.is_following());
        run.holder.settle(run.now, &mut run.out);
        run.now.0 += FINISHED_MS + 30_000;
        run.holder.time(run.now, &mut run.out);
        run.holder.settle(run.now, &mut run.out);
        assert!(
            run.out.iter().any(|effect| matches!(effect, Effect::Play(Verdict::Unseen(_)))),
            "{:?}",
            run.out
        );
    }

    /// REQ-PLY-12: the DJ's command overtakes the answer about the end of the queue before it.
    #[test]
    fn a_play_that_ended_the_queue_is_not_told_again() {
        let mut run = Run::playing(3);
        let State::Playing(playing) = &run.holder.state else { panic!("it does not play") };
        let start = playing.start;
        for second in 1..=200 {
            run.now.0 += 1_000;
            run.holder.heard(run.now, &Heard::Place { start, ms: second * 1_000 }, &mut run.out);
        }
        run.song_ends();
        let (finished, write) = run.last_write().unwrap();
        assert!(matches!(write.body, Body::Finished(_)), "{write:?}");
        run.holder.granted(run.now, grant("ls_2"), None, &mut run.out);
        run.holder.written(run.now, finished, Ok(queue(3, 3, none())), &mut run.out);
        run.now.0 += 30_000;
        run.holder.settle(run.now, &mut run.out);
        assert!(!run.out.iter().any(|effect| matches!(effect, Effect::Play(_))), "{:?}", run.out);
    }

    /// REQ-PLY-01: a second Play is not heard.
    #[test]
    fn play_while_it_plays_here_changes_nothing() {
        let mut run = Run::playing(1);
        run.wait(10_000);
        let place = |ms: u64| serde_json::json!({ "positionMsAt": ms });
        let goes_on = |run: &Run, index, ms, lease| {
            run.holder.goes_on(run.now, &grant(lease), &queue(index, 9, place(ms)))
        };
        let here = run.holder.here(None).unwrap();
        let (index, ms) = (run.holder.index().unwrap(), here.place.position(run.now));
        assert!(goes_on(&run, index, ms, "ls_1"));
        assert!(!goes_on(&run, index + 1, ms, "ls_1"), "another song");
        assert!(!goes_on(&run, index, ms + 20_000, "ls_1"), "another place");
        assert!(!goes_on(&run, index, ms, "ls_2"), "a new lease");
    }

    #[test]
    fn an_own_start_is_told_when_it_sounds() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(1, 7, serde_json::json!({ "positionMs": 5000 })))));
        assert_eq!(run.loaded().map(|it| (it.0, it.1, it.2)), Some(("b".into(), Some("c".into()), 5_000)));
        assert_eq!(run.last_write(), None, "silent, so nothing is written");
        run.sounds();
        let write = run.write();
        assert_eq!(
            (write.body, write.if_match, write.command),
            (track(1, 5_000, Cause::Resume, true), Some(7), None)
        );
    }

    #[test]
    fn heartbeats_go_out_every_renew_ms() {
        let mut run = Run::playing(0);
        run.wait(29_000);
        assert_eq!(run.last_write(), None);
        run.wait(1_000);
        assert_eq!(run.write().body, Body::Heartbeat { ms: 30_000 });
        run.written(Ok(queue(0, 2, none())));
        run.wait(29_999);
        assert_eq!(run.last_write(), None);
    }

    #[test]
    fn songs_and_seeks_are_told_in_order() {
        let mut run = Run::playing(0);
        run.press(Press::Next);
        assert_eq!(run.loaded().map(|it| it.0), Some("b".into()));
        assert_eq!(run.write().body, track(1, 0, Cause::Next, true));
        run.press(Press::Seek { position_ms: 60_000 });
        run.song_ends();
        run.written(Ok(queue(1, 3, none())));
        let write = run.write();
        assert_eq!((write.body, write.if_match), (track(2, 0, Cause::Auto, true), Some(3)));
        run.written(Ok(queue(2, 4, none())));
        assert_eq!(run.last_write(), None, "the seek was in the song before");
        run.press(Press::Seek { position_ms: 9_000 });
        assert_eq!(run.write().body, Body::Seek { ms: 9_000 });
    }

    #[test]
    fn previous_restarts_after_3_s_or_on_the_first_song() {
        for (index, waited, expected) in [(1, 3_000, 0), (1, 3_001, 1), (0, 0, 0)] {
            let mut run = Run::playing(index);
            run.wait(waited);
            run.press(Press::Previous);
            assert_eq!(run.write().body, track(expected, 0, Cause::Previous, true));
        }
    }

    #[test]
    fn a_pause_ends_the_lease_and_is_repeated_until_segno_has_it() {
        let mut run = Run::playing(0);
        run.wait(4_000);
        run.press(Press::Pause);
        assert!(run.is_silenced());
        let write = run.write();
        assert_eq!((write.body, write.if_match), (Body::Paused(Some(place(0, 4_000))), None));
        for _ in 0..50 {
            run.written(Err(WriteFailure::NoAnswer));
            run.wait(10_000);
            assert_eq!(run.last_write().unwrap().1.body, Body::Paused(Some(place(0, 4_000))));
        }
        run.written(Ok(queue(0, 3, serde_json::json!({ "state": "paused" }))));
        assert!(run.is_following());
    }

    /// REQ-SND-08: only a pressed Pause fades out. Segno has it and its place at once all the same.
    #[test]
    fn only_a_pressed_pause_fades_out() {
        let silences = |run: &Run| -> Vec<Sound> {
            let sounds = run.out.iter().filter_map(|effect| match effect {
                Effect::Sound(sound) => Some(sound.clone()),
                _ => None,
            });
            sounds.collect()
        };
        let routed = command("pause", None, none());
        type Pauses<'a> = (&'a str, Sound, &'a dyn Fn(&mut Run));
        let presses: [Pauses; 5] = [
            ("pressed here", Sound::FadeOut, &|run| run.press(Press::Pause)),
            ("pressed elsewhere", Sound::FadeOut, &|run| run.command(routed.clone())),
            ("headphones", Sound::Stop, &|run| run.holder.pause_only_here(run.now, &mut run.out)),
            ("sleep or quit", Sound::Stop, &|run| run.holder.let_go(run.now, &mut run.out)),
            ("no output", Sound::Stop, &|run| run.fails(Reason::NoOutput)),
        ];
        for (name, silence, pause) in presses {
            let mut run = Run::playing(0);
            run.wait(4_000);
            pause(&mut run);
            assert_eq!(silences(&run), [silence], "{name}");
            assert!(matches!(run.write().body, Body::Paused(Some(_))), "{name}");
        }
        let mut run = Run::playing(0);
        run.press(Press::Next);
        assert!(!run.is_silenced(), "{:?}", run.out);
        run.press(Press::Pause);
        run.out.clear();
        run.holder.pause_only_here(run.now, &mut run.out);
        assert_eq!(silences(&run), [Sound::Stop], "headphones go while it fades out");
        let mut run = Run::playing(0);
        run.press(Press::Pause);
        run.written(Ok(queue(0, 3, serde_json::json!({ "state": "paused" }))));
        assert!(run.is_following());
        run.out.clear();
        run.holder.pause_only_here(run.now, &mut run.out);
        assert_eq!(silences(&run), [Sound::Stop], "the same after Segno's answer");
        run.out.clear();
        run.holder.slept(run.now, &mut run.out);
        assert_eq!(silences(&run), [Sound::Stop], "nothing stays open over a sleep");
        run.out.clear();
        run.holder.signed_out(&mut run.out);
        assert_eq!(silences(&run), [Sound::Stop], "nor after sign-out");
        let mut run = Run::playing(0);
        let stop = serde_json::json!({ "commandId": "c_9", "queueId": "q_1", "action": "stop",
            "args": { "leaseId": "ls_1", "reason": "transferred" } });
        run.command(serde_json::from_value(stop).unwrap());
        assert_eq!(silences(&run), [Sound::Stop], "another device took over");
    }

    /// REQ-SND-08: Resume fades in. The beginning of a song and a takeover do not.
    #[test]
    fn only_going_on_after_silence_fades_in() {
        let fades_in = |run: &Run| {
            run.out.iter().rev().find_map(|effect| match effect {
                Effect::Sound(Sound::Load { fades_in, .. }) => Some(*fades_in),
                _ => None,
            })
        };
        let view = |device: &str, state: &str| -> LiveView {
            let queue = serde_json::json!({ "id": "q_1", "items": ["a"], "currentIndex": 0, "positionMs": 0,
                "positionMsAt": 0, "version": 1, "state": state,
                "lease": (state == "playing").then(|| serde_json::json!({ "deviceId": device, "renewMs": 30_000 })) });
            serde_json::from_value(serde_json::json!({ "queue": queue })).unwrap()
        };
        // What the live view showed before the grant and how long ago, the place, and whether it fades in.
        type Views = &'static [(&'static str, &'static str)];
        let cases: [(Views, u64, u64, bool); 6] = [
            (&[], 0, 7_000, true),
            (&[], 0, 0, false),
            (&[("me", "playing"), ("me", "paused")], 0, 7_000, true),
            (&[("phone", "playing")], 60_000, 7_000, false),
            (&[("phone", "playing"), ("me", "playing")], 100, 7_000, false),
            (&[("phone", "playing"), ("phone", "paused")], 5_000, 7_000, true),
        ];
        for (views, ago, ms, expected) in cases {
            let mut run = Run::new();
            for (device, state) in views {
                run.holder.seen(run.now, &view(device, state), &mut run.out);
            }
            run.now.0 += ago;
            run.holder.granted(run.now, grant("ls_1"), Some(place(1, ms)), &mut run.out);
            run.read(Ok(with_songs(queue(1, 1, none()))));
            assert_eq!(fades_in(&run), Some(expected), "{views:?} {ago} {ms}");
        }
        let mut run = Run::new();
        let there = serde_json::json!({ "currentIndex": 1, "positionMs": 50_000 });
        run.command(command("takeover", Some("ls_2"), there));
        run.read(Ok(with_songs(queue(1, 4, none()))));
        assert_eq!(fades_in(&run), Some(false), "Play On to here");
        let mut run = Run::playing(0);
        run.press(Press::Next);
        assert_eq!(fades_in(&run), Some(false), "Next");
    }

    #[test]
    fn a_song_segno_was_not_told_is_in_the_write_that_ends_the_lease() {
        let mut run = Run::playing(0);
        run.press(Press::Seek { position_ms: 1 });
        run.song_ends();
        run.press(Press::Pause);
        assert_eq!(run.last_write().unwrap().1.body, track(1, 0, Cause::Auto, false));
    }

    #[test]
    fn a_pause_that_failed_gives_way_to_a_newer_place() {
        let paused = |more: serde_json::Value| {
            let mut run = Run::playing(0);
            run.press(Press::Pause);
            run.written(Err(WriteFailure::NoAnswer));
            run.wait(1_000);
            run.written(Err(WriteFailure::Conflict(Box::new(queue(0, 9, more)))));
            run
        };
        let paused_there = serde_json::json!({ "state": "paused" });
        assert!(paused(paused_there).is_following(), "it had arrived");
        assert!(paused(serde_json::json!({ "currentIndex": 2 })).is_following(), "another song was chosen");
        assert!(paused(serde_json::json!({ "playedBy": { "deviceId": "phone" } })).is_following());
        let run = paused(serde_json::json!({ "items": ["n", "a", "b"], "currentIndex": 1 }));
        let write = run.write();
        let moved = Place { index: 1, song_id: "a".into(), ms: 0 };
        assert_eq!((write.body, write.if_match), (Body::Paused(Some(moved)), Some(9)));
    }

    #[test]
    fn the_end_of_the_queue() {
        let mut run = Run::playing(3);
        run.song_ends();
        assert_eq!(run.write().body, Body::Finished(place(3, 200_000)));
        run.written(Err(WriteFailure::NoAnswer));
        run.wait(2 * FINISHED_MS);
        let last = track(3, 200_000, Cause::Resume, false);
        assert_eq!(run.last_write().unwrap().1.body, last, "too late for the DJ");
    }

    fn jump(index: usize, song: &str) -> Press {
        Press::Jump { index, song_id: song.into() }
    }

    /// `queue`, after an edit has put "z" before the last song.
    fn edited(version: u64) -> QueueWithSongs {
        let mut queue = queue(0, version, none());
        queue.items = ["a", "b", "c", "z", "d"].map(String::from).to_vec();
        with_songs(queue)
    }

    #[test]
    fn a_jump_right_after_an_edit_waits_for_the_list() {
        for is_told in [true, false] {
            let mut run = Run::playing(0);
            if is_told {
                run.command(command("items", None, none()));
            }
            run.press(jump(3, "z"));
            assert!(run.loaded().is_none() && !run.out.contains(&Effect::Notify(Notice::QueueChanged)));
            run.read(Ok(edited(3)));
            assert_eq!(run.loaded().unwrap().0, "z");
        }
    }

    #[test]
    fn a_read_from_before_the_edit_does_not_refuse_the_jump() {
        let mut run = Run::playing(0);
        run.command(command("items", None, none()));
        run.press(jump(3, "z"));
        run.read(Ok(with_songs(queue(0, 2, none()))));
        assert!(!run.out.contains(&Effect::Notify(Notice::QueueChanged)));
        run.read(Ok(edited(3)));
        assert_eq!(run.loaded().unwrap().0, "z");
    }

    #[test]
    fn a_jump_that_fits_no_list_is_refused() {
        for answer in [Ok(edited(3)), Err(ReadFailure::NoAnswer)] {
            let mut run = Run::playing(0);
            run.press(jump(3, "y"));
            run.read(answer);
            assert!(run.out.contains(&Effect::Notify(Notice::QueueChanged)), "{:?}", run.out);
            assert!(run.loaded().is_none());
        }
    }

    #[test]
    fn a_jump_from_elsewhere_means_the_new_list() {
        let mut run = Run::playing(0);
        run.command(command("items", None, none()));
        run.command(command("jump", None, serde_json::json!({ "index": 3 })));
        assert!(run.loaded().is_none(), "not the song that was there before");
        run.read(Ok(edited(3)));
        run.read(Ok(edited(3)));
        assert_eq!(run.loaded().unwrap().0, "z");
    }

    #[test]
    fn a_jump_from_elsewhere_that_names_its_song_waits_only_when_it_does_not_fit() {
        let jump = |song| command("jump", None, serde_json::json!({ "index": 2, "songId": song }));
        let mut run = Run::playing(0);
        run.command(command("items", None, none()));
        run.command(jump("c"));
        assert_eq!(run.loaded().unwrap().0, "c");

        let mut run = Run::playing(0);
        run.command(jump("z"));
        assert!(run.loaded().is_none(), "not the song that was there before");
        let mut queue = queue(0, 3, none());
        queue.items = ["a", "b", "z", "d"].map(String::from).to_vec();
        run.read(Ok(with_songs(queue)));
        assert_eq!(run.loaded().unwrap().0, "z");
    }

    #[test]
    fn a_last_song_segno_never_heard_of_is_told_before_the_end() {
        let mut run = Run::playing(2);
        run.press(Press::Seek { position_ms: 1 });
        run.song_ends();
        run.song_ends();
        assert_eq!(run.last_write().unwrap().1.body, track(3, 200_000, Cause::Auto, true));
        run.written(Ok(queue(3, 5, none())));
        let write = run.write();
        assert_eq!((write.body, write.if_match), (Body::Finished(place(3, 200_000)), Some(5)));
    }

    #[test]
    fn the_music_goes_on_in_an_outage_and_segno_learns_what_plays() {
        let mut run = Run::playing(0);
        run.song_ends();
        run.written(Err(WriteFailure::NoAnswer));
        run.song_ends();
        run.wait(2 * LIFE);
        assert!(!run.is_silenced());
        run.read(Ok(with_songs(queue(0, 9, serde_json::json!({ "state": "paused" })))));
        assert!(!run.is_silenced(), "that pause is only Segno's expiry");
        let write = run.write();
        assert_eq!(write.if_match, Some(9));
        assert!(
            matches!(write.body, Body::Track { place: Place { index: 2, .. }, cause: Cause::Auto, .. }),
            "{write:?}"
        );
        run.written(Ok(queue(2, 10, none())));
        assert_eq!(run.last_write(), None, "the song in between is not told");
    }

    #[test]
    fn a_song_start_that_did_arrive_is_not_told_twice() {
        let mut run = Run::playing(0);
        run.song_ends();
        run.written(Err(WriteFailure::NoAnswer));
        run.wait(1_000);
        run.read(Ok(with_songs(queue(1, 3, serde_json::json!({ "playedAt": "2026-12-22T04:00:09Z" })))));
        assert_eq!(run.last_write(), None);
        run.wait(31_000);
        assert!(matches!(run.write().body, Body::Heartbeat { .. }));
    }

    #[test]
    fn a_pause_from_elsewhere_during_a_short_outage_counts() {
        let mut run = Run::playing(0);
        run.wait(30_000);
        run.written(Err(WriteFailure::Conflict(Box::new(queue(
            0,
            3,
            serde_json::json!({ "state": "paused" }),
        )))));
        assert!(run.is_silenced() && run.is_following());
    }

    #[test]
    fn a_song_chosen_elsewhere_during_an_outage_is_followed() {
        let mut run = Run::playing(0);
        run.wait(30_000);
        run.written(Err(WriteFailure::Conflict(Box::new(queue(3, 5, none())))));
        run.read(Ok(with_songs(queue(3, 5, none()))));
        assert_eq!(run.loaded().map(|it| it.0), Some("d".into()));
        assert_eq!(run.write().body, track(3, 0, Cause::Resume, true));
    }

    #[test]
    fn a_song_chosen_here_wins() {
        let mut run = Run::playing(0);
        run.press(Press::Next);
        run.written(Err(WriteFailure::Conflict(Box::new(queue(3, 5, none())))));
        run.read(Ok(with_songs(queue(3, 5, none()))));
        assert_eq!(run.loaded(), None);
        assert_eq!(run.write().body, track(1, 0, Cause::Next, true));
    }

    #[test]
    fn a_song_past_the_end_of_a_queue_that_got_shorter_plays_on() {
        let mut run = Run::playing(2);
        run.song_ends();
        assert_eq!(run.write().body, track(3, 0, Cause::Auto, true));
        let shorter = || queue(1, 5, serde_json::json!({ "items": ["a", "c", "d"] }));
        run.written(Err(WriteFailure::Conflict(Box::new(shorter()))));
        run.read(Ok(with_songs(shorter())));
        assert_eq!(run.loaded(), None, "it is not interrupted");
        assert!(!run.is_silenced());
        let place = Place { index: 2, song_id: "d".into(), ms: 0 };
        assert_eq!(run.write().body, Body::Track { place, cause: Cause::Auto, playing: true });
    }

    #[test]
    fn edits_keep_the_song_that_sounds() {
        let edited = |items: serde_json::Value, index: usize| {
            let mut run = Run::playing(1);
            run.command(command("items", None, none()));
            run.read(Ok(with_songs(queue(
                index,
                3,
                serde_json::json!({ "items": items, "positionMsAt": 12 }),
            ))));
            run
        };
        let run = edited(serde_json::json!(["n", "a", "b", "x"]), 2);
        assert_eq!(run.loaded(), None);
        let next = run.out.iter().find_map(|effect| match effect {
            Effect::Sound(Sound::SetNext(next)) => next.as_ref().map(|next| next.song_id.as_str()),
            _ => None,
        });
        assert_eq!((next, run.last_write()), (Some("x"), None));

        let run = edited(serde_json::json!(["a", "c", "d"]), 1);
        let started = run.loaded().map(|it| (it.0, it.2));
        assert_eq!(started, Some(("c".into(), 0)), "it was removed, and nobody heard the next one yet");

        let run = edited(serde_json::json!([]), 0);
        assert!(run.is_silenced());
    }

    #[test]
    fn stop_counts_only_for_the_lease_held_here() {
        let stop = |lease: Option<&str>| command("stop", None, serde_json::json!({ "leaseId": lease }));
        let mut run = Run::playing(0);
        run.command(stop(Some("ls_old")));
        assert!(!run.is_silenced());
        run.command(stop(Some("ls_1")));
        assert!(run.is_silenced() && run.is_following());
        assert_eq!(run.last_write(), None);

        let mut run = Run::playing(0);
        run.command(stop(None));
        assert!(run.is_silenced());

        let mut run = Run::playing(0);
        run.wait(30_000);
        run.written(Err(WriteFailure::Lost));
        assert!(run.is_silenced() && run.is_following());
    }

    #[test]
    fn a_routed_start_is_confirmed_by_the_write_that_says_it_sounds() {
        let mut run = Run::new();
        run.command(command("load", Some("ls_2"), serde_json::json!({ "index": 2, "positionMs": 7 })));
        run.read(Ok(with_songs(queue(2, 4, none()))));
        assert_eq!(run.last_write(), None);
        run.sounds();
        let write = run.write();
        assert_eq!(write.command, Some(("c_9".into(), None)));
        assert_eq!((write.body, write.lease_id), (track(2, 7, Cause::Resume, true), "ls_2".into()));
        run.wait(5_999);
        assert!(!run.is_silenced(), "the answer may still come");
        run.wait(2);
        assert!(run.is_silenced(), "Segno gave the start up, and another device may play");
    }

    #[test]
    fn a_routed_start_without_sound_is_refused() {
        let mut run = Run::new();
        run.command(command("play", Some("ls_2"), none()));
        run.read(Ok(with_songs(queue(0, 4, none()))));
        run.wait(4_000);
        let write = run.write();
        assert_eq!(
            (write.body, write.command),
            (Body::Heartbeat { ms: 0 }, Some(("c_9".into(), Some("cannot_play"))))
        );
        assert!(run.is_silenced() && run.is_following());
    }

    #[test]
    fn a_takeover_goes_on_where_the_other_device_is_by_then() {
        let mut run = Run::new();
        run.command(command(
            "takeover",
            Some("ls_2"),
            serde_json::json!({ "currentIndex": 1, "positionMs": 50_000 }),
        ));
        run.now.0 += 700;
        run.read(Ok(with_songs(queue(1, 4, none()))));
        assert_eq!(run.loaded().map(|it| it.2), Some(50_700));
        run.sounds();
        assert_eq!(run.write().if_match, None);
    }

    #[test]
    fn an_expired_command_is_dropped() {
        let mut run = Run::new();
        let late = SENT.map(|sent| Time(sent.0 + 5_001));
        run.holder.command(run.now, command("play", Some("ls_2"), none()), late, &mut run.out);
        assert_eq!(run.out, []);
    }

    #[test]
    fn presses_while_it_starts_count() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.press(Press::Next);
        run.read(Ok(with_songs(queue(0, 1, none()))));
        assert_eq!(run.loaded().map(|it| it.0), Some("b".into()));
        run.press(Press::Next);
        assert_eq!(run.loaded().map(|it| it.0), Some("c".into()));
        run.press(Press::Pause);
        assert!(run.is_silenced());
        assert_eq!(run.write().body, track(2, 0, Cause::Next, false), "the place is kept");
    }

    /// Whoever sent the Play hears that it came, and not of a fault.
    #[test]
    fn pausing_a_routed_start_answers_it() {
        let mut run = Run::new();
        run.command(command("play", Some("ls_2"), none()));
        run.press(Press::Pause);
        assert!(run.is_silenced());
        let write = run.write();
        assert_eq!((write.body, write.command), (Body::Paused(None), Some(("c_9".into(), None))));
        assert!(!run.out.contains(&Effect::Press(Press::Pause, None)));
    }

    /// The other device sent Play and then Pause while the song still loads. It is not started first.
    #[test]
    fn a_routed_pause_ends_a_start_at_once() {
        for is_read in [false, true] {
            let mut run = Run::new();
            run.command(command("play", Some("ls_2"), none()));
            if is_read {
                run.read(Ok(with_songs(queue(1, 1, none()))));
            }
            run.command(QueueCommand { command_id: "c_10".into(), ..command("pause", None, none()) });
            assert!(run.is_silenced());
            // The last write ends the lease, so the play is answered before it.
            let write = run.write();
            assert_eq!((write.body, write.command), (Body::Playing, Some(("c_9".into(), None))));
            run.written(Ok(queue(1, 2, serde_json::json!({ "state": "playing", "positionMs": 61_000 }))));
            let write = run.write();
            // The place from before Segno's clock ran on, also when the list was not read yet.
            let Body::Paused(Some(place)) = &write.body else { panic!("{:?}", write.body) };
            assert_eq!((place.index, place.ms), (1, if is_read { 0 } else { 61_000 }));
            assert_eq!(write.command, Some(("c_10".into(), None)));
            run.written(Ok(queue(1, 3, serde_json::json!({ "state": "paused" }))));
            assert!(run.holder.is_following());
        }
    }

    /// Pressed twice on the other device, on a slow line.
    #[test]
    fn a_second_routed_pause_is_answered_too() {
        let mut run = Run::new();
        run.command(command("play", Some("ls_2"), none()));
        for id in ["c_10", "c_11"] {
            run.command(QueueCommand { command_id: id.into(), ..command("pause", None, none()) });
        }
        // Segno's clock runs on after the first answer, but nothing is heard.
        let place = Place { index: 1, song_id: "b".into(), ms: 61_000 };
        let writes = [
            ("c_9", Body::Playing, 61_000),
            ("c_10", Body::Playing, 64_000),
            ("c_11", Body::Paused(Some(place)), 61_000),
        ];
        for (id, body, ms) in writes {
            let write = run.write();
            assert_eq!((write.body, write.command), (body, Some((id.into(), None))));
            run.written(Ok(queue(1, 2, serde_json::json!({ "positionMs": ms }))));
        }
        assert!(run.holder.is_following());
    }

    /// Another device takes songs away above the current one, or that one too, while the writes still go out.
    #[test]
    fn the_last_write_names_the_song_by_its_newest_number() {
        for (items, expected) in [("bcd", Some((0, "b"))), ("acd", None)] {
            let mut run = Run::new();
            run.command(command("play", Some("ls_2"), none()));
            run.read(Ok(with_songs(queue(1, 1, none()))));
            run.command(QueueCommand { command_id: "c_10".into(), ..command("pause", None, none()) });
            assert_eq!(run.write().body, Body::Playing);
            let more = serde_json::json!({ "currentIndex": expected.map_or(1, |(index, _)| index), "version": 3,
                "state": "playing", "playedBy": { "deviceId": "me" }, "positionMs": 0 });
            run.written(Ok(answer(items, "xxx", more).queue));
            let Body::Paused(Some(place)) = run.write().body else { panic!("{items}") };
            // What Segno has moved to when the song is gone.
            assert_eq!((place.index, place.song_id.as_str()), expected.unwrap_or((1, "c")), "{items}");
        }
    }

    /// Both devices pressed Play. This one got the newer grant, and is paused before there is any sound.
    #[test]
    fn a_pause_before_the_sound_still_answers_the_start_that_was_replaced() {
        let mut run = Run::new();
        run.command(command("play", Some("ls_1"), none()));
        let own = Grant { granted_at: Some(Time(SENT.unwrap().0 + 5)), ..grant("ls_2") };
        run.holder.granted(run.now, own, None, &mut run.out);
        run.press(Press::Pause);
        let write = run.write();
        assert_eq!((write.lease_id.as_str(), write.command), ("ls_2", Some(("c_9".into(), None))));
        assert_eq!(write.body, Body::Paused(None));
    }

    #[test]
    fn routed_presses_wait_for_the_start_to_be_confirmed() {
        let mut run = Run::new();
        run.command(command("play", Some("ls_2"), none()));
        run.command(command("next", None, none()));
        run.read(Ok(with_songs(queue(0, 1, none()))));
        run.sounds();
        assert_eq!(run.write().body, track(0, 0, Cause::Resume, true));
        run.written(Ok(queue(0, 2, none())));
        let write = run.write();
        assert_eq!((write.body, write.command), (track(1, 0, Cause::Next, true), Some(("c_9".into(), None))));
    }

    #[test]
    fn an_unwanted_grant_is_given_back() {
        let mut run = Run::new();
        run.holder.unwanted(run.now, grant("ls_1"), None, &mut run.out);
        assert_eq!(run.write().body, Body::Paused(None));
        let mut run = Run::playing(0);
        run.holder.unwanted(run.now, grant("ls_0"), None, &mut run.out);
        assert_eq!(run.out, [], "something newer goes on here");
    }

    /// Its grant came while the lease before it was still being ended.
    #[test]
    fn an_unwanted_grant_is_given_back_after_the_one_before_it() {
        for is_stopped in [true, false] {
            let mut run = Run::playing(0);
            run.press(Press::Pause);
            run.holder.unwanted(run.now, grant("ls_1"), None, &mut run.out);
            run.holder.unwanted(run.now, grant("ls_2"), Some(place(2, 5)), &mut run.out);
            assert_eq!(run.write().lease_id, "ls_1");
            if is_stopped {
                run.out.clear();
                run.command(command("stop", None, serde_json::json!({ "leaseId": "ls_1" })));
            } else {
                run.written(Err(WriteFailure::Lost));
            }
            let write = run.write();
            assert_eq!((write.lease_id.as_str(), write.body), ("ls_2", Body::Paused(Some(place(2, 5)))));
            run.written(Ok(queue(2, 9, none())));
            assert!(run.is_following() && run.last_write().is_none());
        }
    }

    /// §7.9.9: done is only what was done.
    #[test]
    fn a_command_that_leads_nowhere_is_refused() {
        let refused = |run: &Run| {
            let write = run.write();
            assert!(matches!(write.body, Body::Heartbeat { .. }), "{write:?}");
            write.command.unwrap().1
        };
        let mut run = Run::playing(3);
        run.command(command("next", None, none()));
        assert_eq!(refused(&run), Some("song_unavailable"));

        // It names no song, and the list it means cannot be read.
        let mut run = Run::playing(0);
        run.command(command("items", None, none()));
        run.command(command("jump", None, serde_json::json!({ "index": 2 })));
        run.read(Err(ReadFailure::NoAnswer));
        assert!(run.loaded().is_none());
        run.wait(1_000);
        run.read(Ok(with_songs(queue(0, 2, none()))));
        assert_eq!(refused(&run), Some("song_unavailable"));

        // A later press took its place.
        let mut run = Run::playing(0);
        run.command(command("jump", None, serde_json::json!({ "index": 2, "songId": "z" })));
        run.press(Press::Next);
        run.read(Ok(with_songs(queue(0, 2, none()))));
        run.written(Ok(queue(1, 3, none())));
        assert_eq!(refused(&run), Some("superseded"));
    }

    /// Architecture 4.2, rule 2: the answer to the write hangs, but the live view shows what became of it.
    #[test]
    fn a_routed_start_is_confirmed_by_the_live_view() {
        for (action, holder, played_at, goes_on) in [
            ("takeover", "me", "2026-12-22T04:00:00Z", true),
            ("takeover", "phone", "2026-12-22T04:00:02Z", false),
            ("play", "me", "2026-12-22T04:00:00Z", false),
            ("play", "me", "2026-12-22T04:00:02Z", true),
        ] {
            let mut run = Run::new();
            let args = serde_json::json!({ "currentIndex": 1, "positionMs": 0 });
            run.command(command(action, Some("ls_2"), args));
            run.read(Ok(with_songs(queue(1, 4, none()))));
            run.sounds();
            let mut view: LiveView = serde_json::from_str("{}").unwrap();
            let lease = serde_json::json!({ "leaseId": null, "deviceId": holder, "renewMs": 30000 });
            view.queue = Some(queue(1, 5, serde_json::json!({ "lease": lease, "playedAt": played_at })));
            run.holder.seen(run.now, &view, &mut run.out);
            run.wait(6_000);
            assert_eq!(run.is_silenced(), !goes_on, "{action} {holder} {played_at}");
        }
    }

    #[test]
    fn a_takeover_is_confirmed_by_a_view_with_the_later_time() {
        for granted in ["2026-12-22T04:00:00Z", "2026-12-22T04:00:00.700Z"] {
            let mut run = Run::new();
            run.command(command(
                "takeover",
                Some("ls_2"),
                serde_json::json!({ "currentIndex": 1, "positionMs": 0 }),
            ));
            run.read(Ok(with_songs(queue(1, 4, none()))));
            run.sounds();
            let mut view: LiveView = serde_json::from_str("{}").unwrap();
            let lease = serde_json::json!({ "leaseId": null, "deviceId": "me", "renewMs": 30000, "grantedAt": granted });
            view.queue = Some(queue(
                1,
                5,
                serde_json::json!({ "lease": lease, "playedAt": "2026-12-22T04:00:00.700Z" }),
            ));
            run.holder.seen(run.now, &view, &mut run.out);
            run.wait(6_000);
            assert!(!run.is_silenced(), "silent with grantedAt {granted}");
        }
    }

    #[test]
    fn a_jump_nobody_can_place_keeps_the_music() {
        let mut run = Run::playing(0);
        run.command(command("items", None, none()));
        run.command(command("jump", None, serde_json::json!({ "index": 2, "songId": "new" })));
        run.read(Err(ReadFailure::NoAnswer));
        run.wait(1_000);
        run.read(Ok(with_songs(queue(0, 2, none()))));
        let why = run.write().command.unwrap().1;
        assert_ne!(why, Some("cannot_play"), "Segno takes the lease back for this one");
    }

    #[test]
    fn a_player_that_says_nothing_is_no_player() {
        let mut run = Run::playing(0);
        run.now.0 += SILENT_MS;
        run.holder.time(run.now, &mut run.out);
        assert!(run.out.contains(&Effect::Notify(Notice::PlaybackFailed(player::Reason::NoOutput))));
        assert_eq!(run.write().body, Body::Paused(Some(place(0, 0))));
    }

    fn skipped(title: &str) -> Effect {
        Effect::Notify(Notice::Skipped { title: title.into() })
    }

    #[test]
    fn a_damaged_song_is_skipped() {
        let mut run = Run::playing(0);
        run.song_ends();
        run.written(Ok(queue(1, 3, none())));
        run.fails(Reason::Unplayable);
        assert!(run.out.contains(&skipped("b")), "{:?}", run.out);
        assert_eq!(run.loaded().unwrap().0, "c");
        assert_eq!(run.write().body, track(2, 0, Cause::Auto, true));
        run.sounds();
        assert!(matches!(run.holder.state, State::Playing(_)));
    }

    #[test]
    fn segno_is_not_told_late_of_a_song_nobody_heard() {
        let mut run = Run::playing(0);
        run.press(Press::Next);
        run.press(Press::Next);
        let (call, _) = run.last_write().unwrap();
        run.fails(Reason::Unplayable);
        run.out.clear();
        run.holder.written(run.now, call, Ok(queue(1, 3, none())), &mut run.out);
        assert_eq!(run.write().body, track(3, 0, Cause::Next, true));
    }

    #[test]
    fn previous_gets_past_a_damaged_song() {
        let mut run = Run::playing(2);
        run.press(Press::Previous);
        run.fails(Reason::Unplayable);
        assert_eq!(run.loaded().unwrap().0, "a");
    }

    #[test]
    fn a_start_goes_on_with_the_song_after_a_damaged_one() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(0, 1, none()))));
        run.fails(Reason::Unplayable);
        assert!(run.out.contains(&skipped("a")));
        assert_eq!(run.loaded().unwrap().0, "b");
        run.out.retain(|effect| !matches!(effect, Effect::Write { .. }));
        run.sounds();
        assert_eq!(run.write().body, track(1, 0, Cause::Auto, true));
    }

    #[test]
    fn a_queue_ends_after_a_damaged_last_song() {
        let mut run = Run::playing(3);
        run.fails(Reason::Unplayable);
        assert!(run.out.contains(&skipped("d")));
        assert!(matches!(run.write().body, Body::Finished(_)));
    }

    #[test]
    fn a_lost_connection_is_no_damaged_song() {
        for reason in [Reason::Broken, Reason::NoOutput] {
            let mut run = Run::playing(0);
            run.fails(reason);
            assert!(run.out.contains(&Effect::Notify(Notice::PlaybackFailed(reason))));
            assert!(matches!(run.write().body, Body::Paused(Some(_))));
        }
    }

    #[test]
    fn a_damaged_last_song_under_repeat_one_ends() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(2, 1, serde_json::json!({ "repeat": "one" })))));
        run.sounds();
        run.press(Press::Next);
        let mut tries = 0;
        while matches!(run.holder.state, State::Playing(_)) {
            tries += 1;
            assert!(tries <= 50, "the last song is tried for ever");
            run.fails(Reason::Unplayable);
        }
    }

    #[test]
    fn previous_over_two_damaged_songs_at_the_start() {
        let mut run = Run::playing(2);
        run.press(Press::Previous);
        let mut heard = vec![];
        for _ in 0..8 {
            let State::Playing(playing) = &run.holder.state else { break };
            heard.push(playing.index);
            if playing.index >= 2 {
                break;
            }
            run.fails(Reason::Unplayable);
        }
        assert_eq!(heard, [1, 0, 1, 2]);
    }

    #[test]
    fn a_seek_does_not_bring_the_old_cause_back() {
        for press in [Press::Previous, Press::Next] {
            let mut run = Run::playing(1);
            run.press(press.clone());
            run.sounds();
            let start = run.start();
            for second in 1..=60 {
                run.now.0 += 1_000;
                run.holder.heard(run.now, &Heard::Place { start, ms: second * 1_000 }, &mut run.out);
            }
            let State::Playing(playing) = &run.holder.state else { panic!() };
            let index = playing.index;
            run.press(Press::Seek { position_ms: 100_000 });
            run.fails(Reason::Unplayable);
            let State::Playing(playing) = &run.holder.state else { panic!() };
            assert_eq!((playing.index, playing.unheard), (index + 1, Some(Cause::Auto)), "{press:?}");
        }
    }

    #[test]
    fn a_command_on_a_damaged_song_is_answered_once() {
        for is_waiting in [false, true] {
            let mut run = Run::playing(0);
            if is_waiting {
                run.press(Press::Seek { position_ms: 5_000 });
            }
            run.command(command("jump", None, serde_json::json!({ "index": 2, "songId": "c" })));
            run.fails(Reason::Unplayable);
            let mut answered = 0;
            let mut last = None;
            for version in 3..8 {
                let Some((call, write)) = run.last_write() else { break };
                answered += usize::from(write.command.is_some());
                last = Some(write.body.clone());
                run.out.clear();
                run.holder.written(run.now, call, Ok(queue(3, version, none())), &mut run.out);
            }
            assert_eq!(answered, 1, "{is_waiting}");
            assert!(matches!(last, Some(Body::Track { place, .. }) if place.index == 3));
        }
    }

    #[test]
    fn a_queue_in_which_every_song_fails_stops() {
        for sounds in [false, true] {
            let mut run = Run::new();
            run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
            run.read(Ok(with_songs(queue(0, 1, serde_json::json!({ "repeat": "all" })))));
            let mut tries = 0;
            while !run.is_silenced() {
                tries += 1;
                assert!(tries <= TOO_MANY, "it races through");
                if sounds {
                    run.sounds();
                }
                run.out.retain(|effect| matches!(effect, Effect::Sound(_)));
                run.fails(Reason::Unplayable);
            }
            assert_eq!(tries, TOO_MANY);
            assert!(run.out.contains(&Effect::Notify(Notice::PlaybackFailed(Reason::Unplayable))));
        }
    }

    /// libmpv says of a song of 0.05 s that it played nothing, although it was heard.
    #[test]
    fn a_very_short_song_is_not_damaged() {
        for (index, sounds) in [(0, false), (0, true), (3, false), (3, true)] {
            let mut run = Run::new();
            run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
            let mut whole = with_songs(queue(index, 1, none()));
            whole.songs.values_mut().for_each(|song| song.duration_ms = 50);
            run.read(Ok(whole));
            if sounds {
                run.sounds();
            }
            run.fails(Reason::Unplayable);
            assert!(!run.out.iter().any(|effect| matches!(effect, Effect::Notify(_))), "{:?}", run.out);
            match index {
                0 => assert_eq!(run.loaded().unwrap().0, "b"),
                _ => assert!(matches!(run.holder.state, State::Leaving(_))),
            }
        }
    }

    #[test]
    fn very_short_songs_that_nobody_hears_are_not_tried_for_ever() {
        for (repeat, sounds) in [("one", false), ("all", false), ("one", true), ("all", true)] {
            let mut run = Run::new();
            run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
            let mut whole = with_songs(queue(0, 1, serde_json::json!({ "repeat": repeat })));
            whole.songs.values_mut().for_each(|song| song.duration_ms = 50);
            run.read(Ok(whole));
            let mut tries = 0;
            while tries < 20 && matches!(run.holder.state, State::Starting(_) | State::Playing(_)) {
                if sounds {
                    run.sounds();
                }
                run.fails(Reason::Unplayable);
                tries += 1;
            }
            assert_eq!(tries, if sounds { 20 } else { TOO_MANY }, "{repeat}");
        }
    }

    #[test]
    fn a_song_that_loads_slowly_is_waited_for() {
        for press in [Press::Next, Press::Seek { position_ms: 150_000 }] {
            let mut run = Run::playing(0);
            run.press(press);
            run.now.0 += START_MS - 1;
            run.holder.time(run.now, &mut run.out);
            assert!(!run.is_silenced(), "{:?}", run.out);
            run.now.0 += 1;
            run.holder.time(run.now, &mut run.out);
            assert!(run.is_silenced());
            assert!(run.out.contains(&Effect::Notify(Notice::DidNotStart)), "the output is not to blame");
        }
    }

    #[test]
    fn the_time_stands_still_until_a_song_is_heard() {
        let mut run = Run::playing(0);
        run.press(Press::Next);
        run.now.0 += 4_000;
        assert_eq!(run.holder.here(None).unwrap().place.position(run.now), 0);
        run.sounds();
        run.now.0 += 1_000;
        assert_eq!(run.holder.here(None).unwrap().place.position(run.now), 1_000);
        run.now.0 += SILENT_MS;
        run.holder.time(run.now, &mut run.out);
        assert!(run.out.contains(&Effect::Notify(Notice::PlaybackFailed(player::Reason::NoOutput))));
    }

    #[test]
    fn after_a_sleep_nothing_plays() {
        let mut run = Run::playing(0);
        run.holder.slept(run.now, &mut run.out);
        assert!(run.is_silenced());
        assert!(matches!(run.write().body, Body::Paused(Some(_))));
    }

    #[test]
    fn the_gain_shown_is_the_one_the_song_plays_with() {
        let list = |version: u64, albums: [&str; 4]| {
            let mut whole = with_songs(queue(0, version, serde_json::json!({ "albumIds": albums })));
            for song in whole.songs.values_mut() {
                song.replay_gain.album_gain_db = Some(-6.0);
                song.replay_gain.track_gain_db = Some(-3.0);
            }
            whole
        };
        let gain = |run: &Run| run.holder.here(None).unwrap().gain.map(|gain| gain.db);
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(list(1, ["x", "x", "y", "y"])));
        run.sounds();
        run.written(Ok(queue(0, 2, none())));
        assert_eq!(gain(&run), Some(-6.0));
        run.command(command("items", None, none()));
        run.read(Ok(list(3, ["x", "y", "x", "y"])));
        assert_eq!(gain(&run), Some(-6.0), "no longer in a run, but it goes on as it began");
        run.song_ends();
        assert_eq!(gain(&run), Some(-3.0));
        run.song_ends();
        assert_eq!(gain(&run), Some(-3.0));
    }

    /// REQ-PLY-02, REQ-DSK-06.
    #[test]
    fn a_pause_on_its_way_into_a_sleep_is_sent_again() {
        let mut run = Run::playing(0);
        run.press(Press::Pause);
        assert!(matches!(run.write().body, Body::Paused(Some(_))));
        run.out.clear();
        run.now.0 += 60_000;
        run.holder.slept(run.now, &mut run.out);
        run.holder.time(run.now, &mut run.out);
        run.wait(1_000);
        assert!(matches!(run.write().body, Body::Paused(Some(_))));
    }

    #[test]
    fn repeat_one_is_a_new_start_each_time() {
        let mut run = Run::playing(0);
        run.command(command("items", None, none()));
        run.read(Ok(with_songs(queue(0, 3, serde_json::json!({ "repeat": "one" })))));
        run.song_ends();
        assert_eq!(run.write().body, track(0, 0, Cause::Repeat, true));
    }
    fn lease(id: &str) -> serde_json::Value {
        serde_json::json!({ "leaseId": id, "deviceId": "me", "renewMs": 30000 })
    }

    #[test]
    fn a_takeover_that_was_not_confirmed_does_not_silence_the_other_device() {
        let mut run = Run::new();
        run.command(command(
            "takeover",
            Some("ls_2"),
            serde_json::json!({ "currentIndex": 1, "positionMs": 0 }),
        ));
        run.read(Ok(with_songs(queue(1, 4, none()))));
        run.sounds();
        run.wait(6_000);
        assert!(run.is_silenced());
        let write = run.last_write().unwrap().1;
        assert_eq!(write.command, Some(("c_9".into(), Some("cannot_play"))));
        assert!(matches!(write.body, Body::Heartbeat { .. }), "a pause would confirm it");
        let mut confirmed = run;
        confirmed.written(Ok(queue(1, 5, none())));
        assert!(
            matches!(confirmed.write().body, Body::Paused(Some(_))),
            "it had arrived: the lease is ours to end"
        );
    }

    /// REQ-CON-08: the other device plays on when the sound here ends before Segno has confirmed the takeover. The sender
    /// of any other start hears that it failed.
    #[test]
    fn a_start_that_ends_before_it_is_confirmed_is_refused() {
        type Ends = fn(&mut Run);
        let ends: [(&str, Ends, &str); 6] = [
            ("no output", |run| run.fails(Reason::NoOutput), "cannot_play"),
            ("a stream that broke off", |run| run.fails(Reason::Broken), "song_unavailable"),
            (
                "no place",
                |run| {
                    run.now.0 += SILENT_MS;
                    run.holder.time(run.now, &mut run.out);
                },
                "cannot_play",
            ),
            ("sleep", |run| run.holder.slept(run.now, &mut run.out), "cannot_play"),
            ("quit", |run| run.holder.let_go(run.now, &mut run.out), "cannot_play"),
            ("headphones", |run| run.holder.pause_only_here(run.now, &mut run.out), "cannot_play"),
        ];
        for action in ["takeover", "play"] {
            for (what, end, why) in ends {
                let what = format!("{action}, {what}");
                let begin = || {
                    let mut run = Run::new();
                    let place = serde_json::json!({ "currentIndex": 1, "positionMs": 0 });
                    run.command(command(action, Some("ls_2"), place));
                    run.read(Ok(with_songs(queue(1, 4, none()))));
                    run.sounds();
                    run
                };
                let mut run = begin();
                run.written(Err(WriteFailure::NoAnswer));
                end(&mut run);
                assert!(run.is_silenced(), "{what}");
                let write = run.write();
                if what == "play, headphones" {
                    // The user ended it. The start did not fail.
                    assert_eq!(write.command, Some(("c_9".into(), None)));
                    continue;
                }
                assert_eq!(write.command, Some(("c_9".into(), Some(why))), "{what}");
                assert!(matches!(write.body, Body::Heartbeat { .. }), "{what}: a pause would confirm it");
                run.written(Err(WriteFailure::Lost));
                assert!(run.last_write().is_none() && run.is_following(), "{what}");

                // Once it is confirmed, Segno gets the place.
                let mut run = begin();
                run.written(Ok(queue(1, 5, none())));
                end(&mut run);
                let write = run.write();
                assert!(matches!(write.body, Body::Paused(Some(_))) && write.command.is_none(), "{what}");
            }
        }
    }

    /// REQ-CON-08: the end of the queue would confirm the takeover as well.
    #[test]
    fn a_damaged_last_song_refuses_a_start_that_is_not_confirmed() {
        for is_confirmed in [false, true] {
            let mut run = Run::new();
            let place = serde_json::json!({ "currentIndex": 3, "positionMs": 0 });
            run.command(command("takeover", Some("ls_2"), place));
            run.read(Ok(with_songs(queue(3, 4, none()))));
            run.sounds();
            run.written(if is_confirmed { Ok(queue(3, 5, none())) } else { Err(WriteFailure::NoAnswer) });
            run.fails(Reason::Unplayable);
            let skipped = run.out.iter().any(|it| matches!(it, Effect::Notify(Notice::Skipped { .. })));
            assert_eq!(skipped, is_confirmed);
            let write = run.write();
            if is_confirmed {
                assert_eq!(write.command, None);
            } else {
                assert!(matches!(write.body, Body::Heartbeat { .. }), "{:?}", write.body);
                assert_eq!(write.command, Some(("c_9".into(), Some("song_unavailable"))));
            }
        }
    }

    // ---- What becomes of a press (REQ-CON-14)

    use Outcome::{Done, Failed, GivenUp};

    #[test]
    fn a_press_while_it_plays_is_done_at_once() {
        let seek = Press::Seek { position_ms: 5_000 };
        for press in [Press::Pause, Press::Next, Press::Previous, seek, jump(2, "c")] {
            let mut run = Run::playing(0);
            run.press(press);
            assert_eq!((run.outcomes(), run.waiting()), (vec![(1, Done)], vec![]));
            assert!(run.out.contains(&Effect::ShowPlace));
        }
        let mut run = Run::playing(3);
        run.press(Press::Next);
        assert_eq!(run.outcomes(), [(1, Failed)]);
        assert!(run.out.contains(&Effect::Notify(Notice::Refused(Code::EndOfQueue))));
    }

    /// Before the first sound.
    #[test]
    fn a_press_during_a_start_is_done_when_the_start_takes_it_up() {
        let begin = |index| {
            let mut run = Run::new();
            run.holder.granted(run.now, grant("ls_1"), Some(place(index, 0)), &mut run.out);
            run
        };
        let mut run = begin(2);
        run.press_as(1, Press::Next);
        run.press_as(2, Press::Next);
        run.press_as(3, Press::Seek { position_ms: 5_000 });
        assert_eq!((run.outcomes(), run.waiting()), (vec![], vec![1, 2, 3]));
        run.read(Ok(with_songs(queue(2, 1, none()))));
        assert_eq!(
            run.outcomes(),
            [(1, Done), (2, GivenUp), (3, Done)],
            "there is no song after the last one"
        );
        assert_eq!(run.waiting(), [0; 0]);

        // The queue is read by now.
        run.out.clear();
        run.press_as(4, Press::Previous);
        run.press_as(5, jump(3, "x"));
        assert_eq!(run.outcomes(), [(4, Done), (5, Failed)]);
        assert!(run.out.contains(&Effect::Notify(Notice::QueueChanged)));
        run.out.clear();
        run.press_as(6, Press::Pause);
        assert_eq!(run.outcomes(), [(6, Done)]);
    }

    #[test]
    fn a_press_that_waits_for_a_start_ends_with_it() {
        type Ends = (&'static str, fn(&mut Run));
        let ends: [Ends; 8] = [
            ("its queue is gone", |run| run.read(Err(ReadFailure::Gone))),
            ("nothing in it can be played", |run| {
                let mut empty = queue(0, 1, none());
                empty.items.clear();
                run.read(Ok(with_songs(empty)));
            }),
            ("no sound in time", |run| run.wait(START_MS)),
            ("a newer start", |run| run.holder.granted(run.now, grant("ls_2"), None, &mut run.out)),
            ("a start from elsewhere", |run| {
                run.command(command("load", Some("ls_2"), serde_json::json!({ "index": 0 })));
            }),
            ("another device took over", |run| {
                run.command(command("stop", None, serde_json::json!({ "leaseId": "ls_1" })));
            }),
            ("sleep", |run| run.holder.slept(run.now, &mut run.out)),
            ("signed out", |run| run.holder.signed_out(&mut run.out)),
        ];
        for (what, end) in ends {
            let mut run = Run::new();
            run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
            run.press(Press::Next);
            end(&mut run);
            assert_eq!((run.outcomes(), run.waiting()), (vec![(1, GivenUp)], vec![]), "{what}");
        }
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.press_as(1, Press::Next);
        run.press_as(2, Press::Pause);
        let mut ended = run.outcomes();
        ended.sort_unstable_by_key(|(id, _)| *id);
        assert_eq!(ended, [(1, GivenUp), (2, Done)]);
    }

    #[test]
    fn a_jump_that_waits_for_the_queue_ends_when_it_is_read() {
        let begin = || {
            let mut run = Run::playing(0);
            run.press(jump(3, "z"));
            assert_eq!((run.outcomes(), run.waiting()), (vec![], vec![1]));
            run
        };
        let mut run = begin();
        run.read(Ok(edited(3)));
        assert_eq!((run.outcomes(), run.waiting()), (vec![(1, Done)], vec![]));

        for answer in [Ok(with_songs(queue(0, 2, none()))), Err(ReadFailure::NoAnswer)] {
            let mut run = begin();
            run.read(answer);
            assert_eq!((run.outcomes(), run.waiting()), (vec![(1, Failed)], vec![]));
            assert!(run.out.contains(&Effect::Notify(Notice::QueueChanged)));
        }

        let mut run = begin();
        run.press_as(2, Press::Next);
        assert_eq!(run.outcomes(), [(1, GivenUp), (2, Done)], "the later press counts");
    }

    #[test]
    fn a_jump_that_waits_for_the_queue_ends_with_the_music() {
        type Ends = (&'static str, fn(&mut Run));
        let ends: [Ends; 7] = [
            ("the queue is gone", |run| run.read(Err(ReadFailure::Gone))),
            ("the queue is empty", |run| {
                let mut empty = queue(0, 3, none());
                empty.items.clear();
                run.read(Ok(with_songs(empty)));
            }),
            ("the end of the queue", |run| run.song_ends()),
            ("no output", |run| run.fails(Reason::NoOutput)),
            ("busy", |run| run.is_busy()),
            ("a pause from elsewhere", |run| run.command(command("pause", None, none()))),
            ("another device took over", |run| {
                run.command(command("stop", None, serde_json::json!({ "leaseId": "ls_1" })));
            }),
        ];
        for (what, end) in ends {
            let mut run = Run::playing(3);
            run.press(jump(4, "z"));
            end(&mut run);
            assert_eq!((run.outcomes(), run.waiting()), (vec![(1, GivenUp)], vec![]), "{what}");
        }
        // A start from elsewhere that Segno has not confirmed.
        let mut run = Run::new();
        run.command(command("play", Some("ls_2"), none()));
        run.read(Ok(with_songs(queue(0, 1, none()))));
        run.sounds();
        run.press(jump(3, "z"));
        run.written(Err(WriteFailure::NoAnswer));
        run.is_busy();
        assert_eq!((run.outcomes(), run.waiting()), (vec![(1, GivenUp)], vec![]));
    }

    fn sent_by(action: &str, from: serde_json::Value) -> QueueCommand {
        let args = serde_json::json!({ "index": 1, "currentIndex": 1, "positionMs": 0 });
        QueueCommand { from: serde_json::from_value(from).unwrap(), ..command(action, Some("ls_2"), args) }
    }

    fn phone() -> Option<Sender> {
        Some(Sender { device_id: "phone".into(), device_name: "Pixel".into() })
    }

    /// REQ-PLY-16: the player decides by it whether it gives way.
    #[test]
    fn the_player_hears_why_a_song_starts() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(1, 1, none()))));
        assert_eq!(run.why(), Some(Why::Pressed));

        let from_phone = || serde_json::json!({ "deviceId": "phone", "deviceName": "Pixel" });
        let nobody = || serde_json::json!(null);
        // One that is not whole does not cost the command.
        let half = || serde_json::json!({ "deviceName": "Pixel" });
        let nameless = || Some(Sender::default());
        let half_sender = Some(Sender { device_id: String::new(), device_name: "Pixel".into() });
        let cases = [
            ("takeover", from_phone(), Why::PlayOn { from: phone() }),
            ("takeover", half(), Why::PlayOn { from: half_sender }),
            (
                "play",
                serde_json::json!({ "deviceId": null, "deviceName": 5 }),
                Why::Asked { from: nameless() },
            ),
            ("play", serde_json::json!("phone"), Why::Asked { from: nameless() }),
            ("play", from_phone(), Why::Asked { from: phone() }),
            ("load", from_phone(), Why::Asked { from: phone() }),
            ("switch", from_phone(), Why::Asked { from: phone() }),
            ("switch", nobody(), Why::Asked { from: None }),
            ("play", serde_json::json!({ "deviceId": "me" }), Why::Pressed),
            ("takeover", serde_json::json!({ "deviceId": "me" }), Why::Pressed),
        ];
        for (action, from, why) in cases {
            let mut run = Run::new();
            run.command(sent_by(action, from));
            run.read(Ok(with_songs(queue(1, 4, none()))));
            assert_eq!(run.why(), Some(why), "{action}");
        }
    }

    /// The player may refuse any load until Segno knows that this computer plays.
    #[test]
    fn a_start_keeps_its_reason_until_it_is_confirmed() {
        let begin = || {
            let mut run = Run::new();
            run.command(sent_by("play", serde_json::json!({ "deviceId": "phone", "deviceName": "Pixel" })));
            run.read(Ok(with_songs(queue(1, 4, none()))));
            run
        };
        let asked = Some(Why::Asked { from: phone() });
        // Before it sounds, and after.
        let mut run = begin();
        run.fails(Reason::Unplayable);
        assert_eq!(run.why(), asked);
        let mut run = begin();
        run.sounds();
        run.written(Err(WriteFailure::NoAnswer));
        run.fails(Reason::Unplayable);
        assert_eq!(run.why(), asked);

        let mut run = begin();
        run.sounds();
        run.written(Ok(queue(1, 5, none())));
        run.fails(Reason::Unplayable);
        assert_eq!(run.why(), Some(Why::GoesOn));
        run.press(Press::Next);
        assert_eq!(run.why(), Some(Why::GoesOn));
    }

    /// Play for exactly what sounds here already. Segno answers with the same lease.
    #[test]
    fn a_play_here_makes_an_unconfirmed_start_one_of_this_computer() {
        let mut run = Run::new();
        run.command(sent_by("play", serde_json::json!({ "deviceId": "phone", "deviceName": "Pixel" })));
        run.read(Ok(with_songs(queue(1, 4, none()))));
        run.sounds();
        run.written(Err(WriteFailure::NoAnswer));
        run.holder.granted_again(run.now, &queue(1, 5, none()), &mut run.out);
        run.fails(Reason::Unplayable);
        assert_eq!(run.why(), Some(Why::Pressed));
    }

    #[test]
    fn a_press_here_makes_the_start_one_of_this_computer() {
        let play = || sent_by("play", serde_json::json!({ "deviceId": "phone", "deviceName": "Pixel" }));
        let answer = || Ok(with_songs(queue(1, 4, none())));
        let mut run = Run::new();
        run.command(play());
        run.press(Press::Next);
        run.read(answer());
        assert_eq!(run.why(), Some(Why::Pressed), "while the queue is read");

        let mut run = Run::new();
        run.command(play());
        run.read(answer());
        run.press(Press::Next);
        assert_eq!(run.why(), Some(Why::Pressed), "while it loads");

        let mut run = Run::new();
        run.command(play());
        run.read(answer());
        run.sounds();
        run.written(Err(WriteFailure::NoAnswer));
        run.press(Press::Next);
        assert_eq!(run.why(), Some(Why::Pressed), "while Segno is told");

        // A Next from the phone is none of this computer.
        let mut run = Run::new();
        run.command(play());
        run.command(QueueCommand { command_id: "c_10".into(), ..command("next", None, none()) });
        run.read(answer());
        assert_eq!(run.why(), Some(Why::Asked { from: phone() }));
    }

    /// REQ-PLY-16: whoever sent it hears that this computer cannot play. Here nobody is told, and no other song is tried.
    #[test]
    fn a_busy_player_refuses_a_start() {
        let is_told = |run: &Run| run.out.iter().any(|effect| matches!(effect, Effect::Notify(_)));
        for action in ["takeover", "play"] {
            for sounded in [false, true] {
                let what = format!("{action}, sounded: {sounded}");
                let mut run = Run::new();
                run.command(sent_by(action, serde_json::json!({ "deviceId": "phone" })));
                run.read(Ok(with_songs(queue(1, 4, none()))));
                if sounded {
                    run.sounds();
                    run.written(Err(WriteFailure::NoAnswer));
                }
                run.is_busy();
                let write = run.write();
                assert_eq!(write.command, Some(("c_9".into(), Some("cannot_play"))), "{what}");
                assert!(matches!(write.body, Body::Heartbeat { .. }), "{what}: a pause would confirm it");
                assert!(!is_told(&run) && run.loaded().is_none() && !run.holder.plays(), "{what}");
            }
        }

        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(1, 1, none()))));
        run.is_busy();
        assert!(matches!(run.write().body, Body::Paused(Some(Place { index: 1, .. }))), "{:?}", run.out);
        assert!(!is_told(&run) && !run.holder.plays());

        let mut run = Run::playing(1);
        run.press(Press::Next);
        run.is_busy();
        assert!(!is_told(&run) && run.loaded().is_none() && !run.holder.plays(), "{:?}", run.out);
        let paused =
            matches!(run.write().body, Body::Track { place: Place { index: 2, .. }, playing: false, .. });
        assert!(paused, "{:?}", run.out);
    }

    #[test]
    fn a_pause_is_told_although_another_device_chose_a_song_meanwhile() {
        let mut run = Run::playing(1);
        run.press(Press::Pause);
        run.written(Err(WriteFailure::NoAnswer));
        run.wait(1_000);
        let chosen = queue(2, 6, serde_json::json!({ "lease": lease("ls_1") }));
        run.written(Err(WriteFailure::Conflict(Box::new(chosen))));
        let write = run.write();
        assert_eq!((write.body, write.if_match), (Body::Paused(None), Some(6)), "their song stays, silent");
    }

    #[test]
    fn a_song_that_went_on_by_itself_is_not_taken_back_by_an_edit() {
        let mut run = Run::playing(0);
        run.song_ends();
        let edited = || queue(0, 6, serde_json::json!({ "items": ["a", "b", "c", "d", "e"] }));
        run.written(Err(WriteFailure::Conflict(Box::new(edited()))));
        run.read(Ok(with_songs(edited())));
        assert_eq!(run.loaded(), None);
        let write = run.write();
        assert_eq!((write.body, write.if_match), (track(1, 0, Cause::Auto, true), Some(6)));
    }

    /// The player turned to the song it had just before it was told of another one.
    #[test]
    fn an_edit_at_the_song_change_never_names_a_song_that_does_not_sound() {
        let edited = |items: serde_json::Value, index: usize| {
            let mut run = Run::playing(0);
            let State::Playing(playing) = &run.holder.state else { panic!() };
            let advanced = Heard::Advanced { from: playing.start, to: playing.prepared.last().unwrap().0 };
            run.command(command("items", None, none()));
            run.read(Ok(with_songs(queue(index, 3, serde_json::json!({ "items": items })))));
            let told_player = run.out.iter().any(|effect| matches!(effect, Effect::Sound(Sound::SetNext(_))));
            run.out.clear();
            run.holder.heard(run.now, &advanced, &mut run.out);
            (run.holder.here(None).unwrap().song_id, run.loaded().map(|it| it.0), told_player)
        };
        let shown = |song: &str| song.to_owned();
        assert_eq!(edited(serde_json::json!(["a", "z", "b", "c"]), 0), (shown("z"), Some("z".into()), true));
        assert_eq!(edited(serde_json::json!(["a", "c", "d"]), 0), (shown("c"), Some("c".into()), true));
        let same = "the same song follows, so nothing is loaded again";
        assert_eq!(edited(serde_json::json!(["n", "a", "b", "c"]), 1), (shown("b"), None, false), "{same}");
        assert_eq!(edited(serde_json::json!(["a", "b", "c", "e"]), 0), (shown("b"), None, false), "{same}");
    }

    #[test]
    fn an_edit_during_a_routed_start_keeps_its_answer() {
        for (items, index, starts) in [(["n", "a", "b"], 2, None), (["a", "c", "d"], 1, Some("c"))] {
            let mut run = Run::new();
            run.command(command("play", Some("ls_2"), none()));
            run.read(Ok(with_songs(queue(1, 4, none()))));
            run.sounds();
            let edited = || queue(index, 5, serde_json::json!({ "items": items, "state": "paused" }));
            run.written(Err(WriteFailure::Conflict(Box::new(edited()))));
            run.read(Ok(with_songs(edited())));
            assert_eq!(run.loaded().map(|it| it.0), starts.map(String::from));
            let write = run.write();
            let place = Place { index, song_id: items[index].into(), ms: 0 };
            assert_eq!(write.body, Body::Track { place, cause: Cause::Resume, playing: true });
            assert_eq!(write.command, Some(("c_9".into(), None)));
        }
    }

    #[test]
    fn a_late_grant_of_an_older_press_does_not_win() {
        let mut run = Run::playing(0);
        let late = Grant { queue_id: "q_0".into(), granted_at: Some(Time(2_000)), ..grant("ls_0") };
        run.holder.unwanted(run.now, late, None, &mut run.out);
        assert_eq!(
            run.out,
            [Effect::Press(Press::Switch { queue_id: "q_1".into(), index: None, here: false }, None)]
        );
    }

    #[test]
    fn play_after_a_slow_pause_is_asked_for_again_once() {
        let mut run = Run::playing(0);
        run.press(Press::Pause);
        run.out.clear();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(0, 3, none()))));
        run.sounds();
        run.written(Err(WriteFailure::Lost));
        assert!(run.out.contains(&Effect::Press(Press::Play, None)));

        let mut run = Run::playing(0);
        run.wait(30_000);
        run.written(Err(WriteFailure::Lost));
        assert!(!run.out.contains(&Effect::Press(Press::Play, None)));
    }

    #[test]
    fn a_start_leaves_room_before_the_end() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(1, 7, serde_json::json!({ "positionMs": 199_500 })))));
        assert_eq!(run.loaded().map(|it| it.2), Some(198_000));
    }

    /// A start waits for its answer while the song changes by itself. Both writes go to their own numbers in the new list.
    #[test]
    fn a_new_list_before_the_answer_to_the_start_keeps_each_song_at_its_number() {
        let mut run = Run::new();
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(0, 1, none()))));
        run.sounds();
        let (call, first) = run.last_write().unwrap();
        assert!(matches!(first.body, Body::Track { place: Place { index: 0, .. }, .. }));
        let from = run.start();
        let State::Playing(playing) = &run.holder.state else { panic!() };
        let to = playing.prepared.last().unwrap().0;
        run.holder.heard(run.now, &Heard::Advanced { from, to }, &mut run.out);
        run.command(command("items", None, none()));
        run.holder.written(
            run.now,
            call,
            Err(WriteFailure::Conflict(Box::new(queue(0, 2, none())))),
            &mut run.out,
        );
        run.read(Ok(with_songs(queue(0, 2, none()))));
        let Body::Track { place, .. } = run.write().body else { panic!() };
        assert_eq!((place.index, place.song_id.as_str()), (0, "a"));
    }

    /// A pause that never came through does not make a much later one from another device undone.
    #[test]
    fn a_lease_lost_long_after_a_pause_was_overtaken_stays_lost() {
        let mut run = Run::playing(1);
        run.press(Press::Pause);
        run.holder.granted(run.now, grant("ls_1"), None, &mut run.out);
        run.read(Ok(with_songs(queue(1, 3, none()))));
        run.sounds();
        run.written(Ok(queue(1, 4, none())));
        run.wait(30_000);
        run.written(Err(WriteFailure::Lost));
        assert!(!run.out.contains(&Effect::Press(Press::Play, None)), "{:?}", run.out);
    }

    /// The other device took over some milliseconds before Pause was pressed here. The music has to stop there.
    #[test]
    fn a_pause_that_a_take_over_overtook_goes_to_the_other_device() {
        for by_stop in [true, false] {
            let mut run = Run::playing(1);
            run.press(Press::Pause);
            if by_stop {
                run.command(command(
                    "stop",
                    None,
                    serde_json::json!({ "leaseId": "ls_1", "reason": "transferred" }),
                ));
            }
            if !by_stop {
                run.written(Err(WriteFailure::Lost));
            }
            let pauses =
                run.out.iter().filter(|effect| **effect == Effect::Press(Press::Pause, None)).count();
            assert_eq!(pauses, 1, "{by_stop}: {:?}", run.out);
            assert!(run.holder.is_following());
        }
    }

    /// After a time without a connection, the music on the other device may be newer than this pause.
    #[test]
    fn a_pause_that_was_long_on_its_way_stops_no_other_device() {
        let mut run = Run::playing(1);
        run.press(Press::Pause);
        run.written(Err(WriteFailure::NoAnswer));
        run.wait(1_000);
        run.written(Err(WriteFailure::Lost));
        assert!(!run.out.contains(&Effect::Press(Press::Pause, None)), "{:?}", run.out);
    }

    /// Pressed while the music is on its way here: the pause itself cancels the take-over, and nothing went wrong.
    #[test]
    fn a_pause_during_a_take_over_is_no_fault() {
        let mut run = Run::new();
        let there = serde_json::json!({ "currentIndex": 1, "positionMs": 0 });
        run.command(command("takeover", Some("ls_2"), there));
        run.press(Press::Pause);
        // It goes on as the user's press: Segno's answer says what becomes of it.
        assert!(run.out.contains(&Effect::Press(Press::Pause, Some(PressId(1)))));
        assert_eq!(run.outcomes(), []);
        assert!(!run.out.iter().any(|effect| matches!(effect, Effect::Write { .. })), "{:?}", run.out);
        assert!(run.holder.is_following());
    }

    /// Two devices press Play at once, and both grants are for this computer. The newer one plays, the older one is
    /// answered too.
    #[test]
    fn a_routed_start_that_a_newer_grant_ends_is_confirmed() {
        for overtaken in [true, false] {
            let mut run = Run::new();
            let own = Grant { granted_at: Some(Time(SENT.unwrap().0 + 5)), ..grant("ls_2") };
            let routed = command("play", Some("ls_1"), none());
            if overtaken {
                run.command(routed);
                run.holder.granted(run.now, own, None, &mut run.out);
            } else {
                run.holder.granted(run.now, own, None, &mut run.out);
                run.command(routed);
            }
            run.read(Ok(with_songs(queue(1, 3, none()))));
            run.sounds();
            run.written(Ok(queue(1, 4, none())));
            let write = run.write();
            assert_eq!(write.lease_id, "ls_2");
            assert_eq!(write.command, Some(("c_9".into(), None)), "{overtaken}");
        }
    }

    #[test]
    fn a_lease_is_older_than_the_one_that_came_after_it() {
        let mut run = Run::new();
        let at = |id: &str, ms: u64| Grant { granted_at: Some(Time(ms)), ..grant(id) };
        assert!(!run.holder.is_older(&at("ls_1", 1)));
        run.holder.granted(run.now, at("ls_2", 2), None, &mut run.out);
        assert!(run.holder.is_older(&at("ls_1", 1)));
        assert!(!run.holder.is_older(&at("ls_2", 1)), "the same one");
        assert!(!run.holder.is_older(&at("ls_3", 3)));
        assert!(!run.holder.is_older(&grant("ls_3")), "nobody knows");
    }

    /// A line too slow for the song: the clock stands, and only a wait as long as a start may take is a fault.
    #[test]
    fn a_wait_for_more_of_the_song_is_no_missing_output() {
        let mut run = Run::playing(1);
        let start = run.start();
        for _ in 0..9 {
            run.now.0 += 1_000;
            run.holder.time(run.now, &mut run.out);
            run.holder.heard(run.now, &Heard::Waiting(start), &mut run.out);
        }
        assert!(!run.out.iter().any(|effect| matches!(effect, Effect::Notify(_))), "{:?}", run.out);
        let here = run.holder.here(None).unwrap().place;
        assert!(!here.running && here.position_ms <= REPORT_MS, "{here:?}");
        run.holder.heard(run.now, &Heard::Place { start, ms: 1_500 }, &mut run.out);
        assert!(run.holder.here(None).unwrap().place.running);
        run.holder.heard(run.now, &Heard::Waiting(start), &mut run.out);
        run.now.0 += START_MS;
        run.holder.time(run.now, &mut run.out);
        assert!(run.out.contains(&Effect::Notify(Notice::DidNotStart)));
    }
}
