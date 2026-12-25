//! What goes to Segno when the user presses something: in order, each with its own id, until its result is known
//! (REQ-CON-05 to 07, 11; §7.9.5, §7.9.9).

use super::{Steady, edit::Edit};
use crate::{
    api::{self, CommandAnswer, Lease, Queue, QueueState, Repeat},
    http::Code,
    player::Reason,
};

/// A press waits this long for the answer to the one before it.
const PATIENCE_MS: u64 = 2_000;
/// After this time a press has failed.
const LONGEST_MS: u64 = 10_000;

/// Names one press. The core counts from 1, so an app can use 0 for "none".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PressId(pub u64);

/// What became of a press (REQ-CON-14). Each gets exactly one. The words are in the notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The live view shows it by now, but for the exceptions in architecture 5.1.
    Done,
    /// Nobody waits for it any more. Segno may have carried it out all the same: the live view tells what is true.
    GivenUp,
    /// Not carried out, or not known to be. A notice says why.
    Failed,
}

/// What the live view has to show before a press that Segno has carried out is `Done`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Awaits {
    /// This queue in this version, or a newer one.
    Queue { id: String, version: u64 },
    /// The device's result comes after the view of the change (§7.9.9), so only a new connection still owes one.
    FirstView,
}

/// Something the user does that Segno carries out or passes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    Play,
    /// Play on this computer, wherever the music was: what a headphone's button means.
    PlayHere,
    Pause,
    /// Pause what plays or starts on this computer, and nothing elsewhere: what lost headphones mean. Segno has no such
    /// command, so it is never sent.
    PauseHere,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    /// `song_id` guards against a list that changed meanwhile.
    Jump {
        index: usize,
        song_id: String,
    },
    Load {
        what: Load,
        index: usize,
        position_ms: u64,
    },
    /// Clear: an empty queue becomes the live one.
    New,
    /// Another queue becomes the live one. Without `index` it goes on at its place. `here`: on this computer.
    Switch {
        queue_id: String,
        index: Option<usize>,
        here: bool,
    },
    SkipAlbum,
    /// Without an album it is the one that plays.
    Dislike {
        album_id: Option<String>,
    },
    Shuffle(bool),
    Repeat(Repeat),
    /// Play On.
    Transfer {
        device_id: String,
    },
    Edit(Edit),
}

impl Press {
    /// Music may start with it, here or elsewhere.
    pub fn can_start(&self) -> bool {
        matches!(
            self,
            Self::Play
                | Self::PlayHere
                | Self::Load { .. }
                | Self::Switch { .. }
                | Self::Jump { .. }
                | Self::Transfer { .. }
        )
    }

    /// Music starts with it on this computer or not at all. For the others Segno decides where.
    pub fn starts_only_here(&self, own_id: &str) -> bool {
        match self {
            Self::PlayHere | Self::Switch { here: true, .. } => true,
            Self::Transfer { device_id } => device_id == own_id,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    Album(String),
    Playlist(String),
    Station(String),
    Songs { ids: Vec<String>, name: Option<String> },
    Artist { id: String, order: ArtistOrder, shuffle: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistOrder {
    Discography,
    Newest,
    Best,
}

/// Why a call to Segno brought nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Segno may or may not have carried it out.
    NoAnswer,
    Refused(Code),
    /// The list is not the one the press was meant for. This is how it is now.
    Changed(QueueList),
}

/// The songs of a queue, as they were at some moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueList {
    pub queue_id: String,
    pub items: Vec<String>,
}

impl QueueList {
    pub fn of(queue: &Queue) -> Self {
        Self { queue_id: queue.id.clone(), items: queue.items.clone() }
    }

    /// Without a queue, the first edit gets one made.
    pub fn is_of(&self, queue_id: &str) -> bool {
        self.queue_id == queue_id || self.queue_id.is_empty()
    }

    /// An edit made for this list, for the one there is now.
    pub(super) fn again(&self, edit: &Edit, now: &Self) -> Option<Edit> {
        self.is_of(&now.queue_id).then(|| edit.again(&self.items, &now.items)).flatten()
    }
}

/// Why something was not added to the queue: its songs could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddFailure {
    NoAnswer,
    /// It is not in the library any more.
    Gone,
    /// Segno answered something else.
    Failed,
    /// There are no songs in it.
    Empty,
}

/// One line for the user. The app has the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The other device did not react.
    DidNotRespond {
        device: String,
    },
    /// The other device said that it cannot, with Segno's name for the reason.
    CouldNot {
        device: String,
        reason: String,
    },
    SegnoDidNotAnswer,
    Refused(Code),
    /// The queue changed meanwhile, so the edit or the picked song no longer fits.
    QueueChanged,
    /// This was not added to the queue. What was added after it is.
    NotAdded(AddFailure),
    /// Every song of it is gone from the library.
    NothingToPlay,
    /// No sound came in time.
    DidNotStart,
    PlaybackFailed(Reason),
    /// This song is damaged. The music goes on with the next one, or the queue is over.
    Skipped {
        title: String,
    },
    /// Segno took the dislike: this album never plays on the DJ again.
    Disliked {
        album_id: String,
    },
    /// Segno did not take the stars; the old ones are back.
    NotRated,
    /// A mistake in the app itself. Playing here has stopped.
    Internal,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Sends the press to Segno. The answer comes back with the same id.
    Call {
        id: String,
        press: Press,
    },
    /// Segno wants this computer to play. When the grant is not `wanted` any more, it has to be ended (architecture 4.2, rule 5).
    Granted {
        lease: Lease,
        queue: Box<Queue>,
        wanted: bool,
        pressed: Steady,
        of: Option<PressId>,
    },
    Notify(Notice),
    /// Segno has carried it out.
    Answered {
        of: PressId,
        awaits: Awaits,
    },
    Over {
        of: PressId,
        outcome: Outcome,
    },
}

/// Nobody waits for a press that the core added itself.
fn over(of: Option<PressId>, outcome: Outcome) -> Option<Effect> {
    of.map(|of| Effect::Over { of, outcome })
}

/// A press of ours that Segno sent back to this computer.
#[derive(Debug, PartialEq, Eq)]
pub struct Back {
    pub press: Press,
    pub of: Option<PressId>,
    /// This computer was paused after it, see `Lane::pause_only_here`.
    pub not_here: bool,
    /// A start that a pause ended does not come back.
    pub is_wanted: bool,
}

#[derive(Debug)]
struct Entry {
    id: String,
    /// `None`: the core added it itself.
    of: Option<PressId>,
    press: Press,
    /// The list that an edit was made for.
    seen: QueueList,
    made: Steady,
    stage: Stage,
    /// Pause was pressed after it, before its answer was there.
    unwanted: bool,
    /// Only this computer was paused after it. Elsewhere the music may still start.
    not_here: bool,
    /// The one repetition with the same id is used up.
    repeated: bool,
    /// A result that came before the answer.
    early: Option<Result<(), String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Queued,
    Asked {
        at: Steady,
    },
    /// Segno passed it on to this device.
    Sent {
        at: Steady,
        device: String,
    },
}

#[derive(Debug)]
pub struct Lane {
    entries: Vec<Entry>,
    /// Different in every run of the app, so an id is never used twice.
    run: u64,
    count: u64,
}

impl Lane {
    pub fn new(run: u64) -> Self {
        Self { entries: Vec::new(), run, count: 0 }
    }

    pub fn press(&mut self, now: Steady, press: Press) -> Vec<Effect> {
        if press == Press::Pause {
            self.pause_here();
        }
        self.add(now, press);
        self.go_on(now)
    }

    /// `seen` is the live queue when it was pressed.
    pub fn edit(&mut self, now: Steady, edit: Edit, seen: QueueList) -> Vec<Effect> {
        self.add(now, Press::Edit(edit));
        if let Some(entry) = self.entries.last_mut() {
            entry.seen = seen;
        }
        self.go_on(now)
    }

    /// The user paused: what is not answered yet must not start music any more.
    pub fn pause_here(&mut self) {
        // What becomes of an edit is told all the same.
        self.no_longer_wanted(|press| !matches!(press, Press::Edit(_)));
    }

    /// Only what plays here was paused: a press without an answer may start music on other devices, but not here.
    pub fn pause_only_here(&mut self, own_id: &str) -> Vec<Effect> {
        let is_over =
            |entry: &mut Entry| entry.stage == Stage::Queued && entry.press.starts_only_here(own_id);
        let gone = self.entries.extract_if(.., is_over);
        let effects = gone.filter_map(|entry| over(entry.of, Outcome::GivenUp)).collect();
        for entry in &mut self.entries {
            // Also one that Segno sent on already: it can come back, see `take_back`.
            entry.not_here = true;
            if !matches!(entry.stage, Stage::Sent { .. }) && entry.press.starts_only_here(own_id) {
                // Sent once more it could take the music from the device that plays.
                (entry.unwanted, entry.repeated) = (true, true);
            }
        }
        effects
    }

    /// Whose the newest press is, and whether it had waited since before such a pause.
    pub fn newest_is(&mut self, of: Option<PressId>, not_here: bool) {
        if let Some(entry) = self.entries.last_mut() {
            (entry.of, entry.not_here) = (of, not_here);
        }
    }

    /// The presses that are still on their way.
    pub fn presses(&self) -> impl Iterator<Item = PressId> {
        self.entries.iter().filter_map(|entry| entry.of)
    }

    /// The session is over. A lease that still comes is given back.
    pub fn signed_out(&mut self) -> Vec<Effect> {
        self.entries.drain(..).filter_map(|entry| over(entry.of, Outcome::GivenUp)).collect()
    }

    fn no_longer_wanted(&mut self, which: impl Fn(&Press) -> bool) {
        let unanswered =
            |entry: &&mut Entry| !matches!(entry.stage, Stage::Sent { .. }) && which(&entry.press);
        self.entries.iter_mut().filter(unanswered).for_each(|entry| entry.unwanted = true);
    }

    /// The computer slept. What waited then is no longer wanted, only a Pause still goes out. Nobody is told what
    /// became of the rest: that was long ago. A grant that comes all the same is ended.
    pub fn slept(&mut self, now: Steady) -> Vec<Effect> {
        self.no_longer_wanted(|_| true);
        let is_over = |entry: &mut Entry| match entry.stage {
            Stage::Queued => entry.press != Press::Pause,
            Stage::Asked { at } | Stage::Sent { at, .. } => now.since(at) >= LONGEST_MS,
        };
        let gone = self.entries.extract_if(.., is_over);
        let mut effects: Vec<_> = gone.filter_map(|entry| over(entry.of, Outcome::GivenUp)).collect();
        effects.extend(self.go_on(now));
        effects
    }

    /// A new queue is on its way.
    pub fn makes_queue(&self) -> bool {
        self.entries.iter().any(|entry| entry.press == Press::New)
    }

    /// Songs are on their way into the queue.
    pub fn is_adding(&self) -> bool {
        self.entries.iter().any(|entry| matches!(&entry.press, Press::Edit(edit) if edit.adds()))
    }

    /// The device that the music is on its way to, by the newest press for that.
    pub fn moving_to(&self) -> Option<&str> {
        self.entries.iter().rev().filter(|entry| !entry.unwanted).find_map(|entry| match &entry.press {
            Press::Transfer { device_id } => Some(device_id.as_str()),
            _ => None,
        })
    }

    pub fn is_seeking(&self) -> bool {
        self.entries.iter().any(|entry| matches!(entry.press, Press::Seek { .. }))
    }

    /// Something may still be answered with a lease for this computer.
    pub fn is_waiting(&self) -> bool {
        self.entries.iter().any(|entry| !matches!(entry.stage, Stage::Sent { .. }))
    }

    /// Ends a press of ours that Segno sent back to this computer. Its result says nothing any more.
    pub fn take_back(&mut self, id: &str) -> Option<Back> {
        let place = self.entries.iter().position(|entry| entry.id == id)?;
        let Entry { press, of, not_here, unwanted, .. } = self.entries.remove(place);
        let is_wanted = !unwanted || !press.can_start();
        Some(Back { press, of, not_here, is_wanted })
    }

    pub fn owns(&self, id: &str) -> bool {
        self.entries.iter().any(|entry| entry.id == id)
    }

    pub fn answer(&mut self, now: Steady, id: &str, answer: Result<CommandAnswer, Failure>) -> Vec<Effect> {
        let mut effects = Vec::new();
        let Some(place) = self.entries.iter().position(|entry| entry.id == id) else {
            // Too late for the press, but the lease is there all the same.
            if let Ok(CommandAnswer {
                outcome: api::Outcome::PlayHere,
                lease: Some(lease),
                queue: Some(queue),
                ..
            }) = answer
            {
                effects.push(Effect::Granted { lease, queue, wanted: false, pressed: now, of: None });
            }
            return effects;
        };
        if let (Ok(_), Press::Dislike { album_id: Some(album_id) }) = (&answer, &self.entries[place].press) {
            effects.push(Effect::Notify(Notice::Disliked { album_id: album_id.clone() }));
        }
        if let Ok(CommandAnswer { queue: Some(queue), .. }) = &answer {
            self.follow(&QueueList::of(queue), &mut effects);
        }
        // What waits comes after it, so its place is the same.
        let newest = self.entries[place + 1..].iter().all(|entry| entry.stage == Stage::Queued);
        let entry = &mut self.entries[place];
        let Stage::Asked { at } = entry.stage else { return effects };
        match answer {
            Ok(CommandAnswer {
                outcome: api::Outcome::PlayHere,
                lease: Some(lease),
                queue: Some(queue),
                ..
            }) => {
                let entry = self.entries.remove(place);
                let wanted = !entry.unwanted && !entry.not_here;
                effects.push(Effect::Granted { lease, queue, wanted, pressed: at, of: entry.of });
            }
            Ok(CommandAnswer { outcome: api::Outcome::Sent, target, .. }) => {
                let device = target.and_then(|target| target.device_name).unwrap_or_default();
                entry.stage = Stage::Sent { at, device };
                let started_after_pause = entry.unwanted && entry.press != Press::Pause;
                if let Some(result) = entry.early.take() {
                    self.finish(place, result, &mut effects);
                }
                let pause_follows = self
                    .entries
                    .iter()
                    .any(|entry| entry.press == Press::Pause && entry.stage == Stage::Queued);
                if started_after_pause && !pause_follows {
                    self.add(now, Press::Pause);
                }
            }
            Ok(answer) => {
                let entry = self.entries.remove(place);
                // Segno only moves to the picked song. It leaves a paused queue paused (§7.9.5).
                let silent = answer.queue.as_ref().is_some_and(|queue| queue.state != QueueState::Playing);
                if silent && !entry.unwanted && matches!(entry.press, Press::Jump { .. }) {
                    self.add(now, Press::Play);
                    self.newest_is(entry.of, entry.not_here);
                } else if let (Some(of), Some(queue)) = (entry.of, answer.queue) {
                    let awaits = Awaits::Queue { id: queue.id.clone(), version: queue.version };
                    effects.push(Effect::Answered { of, awaits });
                } else {
                    effects.extend(over(entry.of, Outcome::Done));
                }
            }
            Err(Failure::NoAnswer) if !entry.repeated && newest => {
                entry.repeated = true;
                effects.push(Effect::Call { id: entry.id.clone(), press: entry.press.clone() });
            }
            Err(Failure::Changed(now_there)) if !entry.repeated => {
                // Segno did nothing, so this is a new press with a new id (§7.9.5). It keeps its turn.
                let again = match &entry.press {
                    Press::Edit(edit) => entry.seen.again(edit, &now_there).map(Press::Edit),
                    _ => None,
                };
                match again {
                    Some(press) => {
                        let id = self.new_id();
                        let entry = &mut self.entries[place];
                        (entry.id, entry.press, entry.repeated) = (id, press, true);
                        entry.seen = now_there;
                        effects.push(Effect::Call { id: entry.id.clone(), press: entry.press.clone() });
                    }
                    None => {
                        let entry = self.entries.remove(place);
                        effects.push(Effect::Notify(Notice::QueueChanged));
                        effects.extend(over(entry.of, Outcome::Failed));
                    }
                }
            }
            Err(failure) => {
                let notice = match failure {
                    Failure::Changed(_) => Notice::QueueChanged,
                    Failure::NoAnswer => Notice::SegnoDidNotAnswer,
                    Failure::Refused(code) => Notice::Refused(code),
                };
                let entry = self.entries.remove(place);
                effects.extend(failed(&entry, notice));
            }
        }
        effects.extend(self.go_on(now));
        effects
    }

    /// The edits that wait were made for the songs before these. One that makes no sense any more is not sent, nor one for
    /// another queue than the one that is live now.
    fn follow(&mut self, songs: &QueueList, effects: &mut Vec<Effect>) {
        self.entries.retain_mut(|entry| {
            let Press::Edit(edit) = &entry.press else { return true };
            if entry.stage != Stage::Queued || !edit.has_place() || entry.seen == *songs {
                return true;
            }
            match entry.seen.again(edit, songs) {
                Some(again) => {
                    (entry.press, entry.seen) = (Press::Edit(again), songs.clone());
                    true
                }
                None => {
                    effects.push(Effect::Notify(Notice::QueueChanged));
                    effects.extend(over(entry.of, Outcome::Failed));
                    false
                }
            }
        });
    }

    /// Another queue is live now. The edits that wait for the one before are not sent.
    pub fn queue_changed(&mut self, queue_id: &str) -> Vec<Effect> {
        let is_over = |entry: &mut Entry| {
            let has_place = matches!(&entry.press, Press::Edit(edit) if edit.has_place());
            entry.stage == Stage::Queued && has_place && !entry.seen.is_of(queue_id)
        };
        let gone = self.entries.extract_if(.., is_over);
        gone.flat_map(|entry| [Some(Effect::Notify(Notice::QueueChanged)), over(entry.of, Outcome::Failed)])
            .flatten()
            .collect()
    }

    /// `command.done` or `command.failed` with its reason. One that is not ours, or came too late, does nothing.
    /// `is_silent`: by the live view nothing plays, so a pause has what it wanted, whoever did it.
    pub fn result(&mut self, id: &str, result: Result<(), String>, is_silent: bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(place) = self.entries.iter().position(|entry| entry.id == id) {
            let result = result.or_else(|why| {
                if is_silent && self.entries[place].press == Press::Pause { Ok(()) } else { Err(why) }
            });
            match self.entries[place].stage {
                Stage::Sent { .. } => self.finish(place, result, &mut effects),
                _ => self.entries[place].early = Some(result),
            }
        }
        effects
    }

    pub fn time(&mut self, now: Steady, is_silent: bool) -> Vec<Effect> {
        let is_over = |entry: &mut Entry| match entry.stage {
            // Music has to stop, however late. Nobody wants the rest any more.
            Stage::Queued => entry.press != Press::Pause && now.since(entry.made) >= LONGEST_MS,
            Stage::Asked { at } | Stage::Sent { at, .. } => now.since(at) >= LONGEST_MS,
        };
        let mut effects = Vec::new();
        for entry in self.entries.extract_if(.., is_over) {
            if is_silent && !entry.unwanted && entry.press == Press::Pause {
                effects.extend(over(entry.of, Outcome::Done));
                continue;
            }
            let notice = match &entry.stage {
                Stage::Sent { device, .. } => Notice::DidNotRespond { device: device.clone() },
                Stage::Queued | Stage::Asked { .. } => Notice::SegnoDidNotAnswer,
            };
            // One line is enough for several.
            let news = failed(&entry, notice).into_iter().filter(|effect| !effects.contains(effect));
            effects.extend(news.collect::<Vec<_>>());
        }
        effects.extend(self.go_on(now));
        effects
    }

    pub fn next_time(&self) -> Option<Steady> {
        let queued = self.entries.iter().any(|entry| entry.stage == Stage::Queued);
        let asked = self.entries.iter().filter_map(|entry| match entry.stage {
            Stage::Asked { at } => Some(at),
            _ => None,
        });
        // The next press waits for the newest question only.
        let go_on = asked.max().filter(|_| queued).map(|at| Steady(at.0 + PATIENCE_MS));
        let ends = self.entries.iter().filter_map(|entry| match entry.stage {
            Stage::Queued if entry.press == Press::Pause => None,
            Stage::Queued => Some(Steady(entry.made.0 + LONGEST_MS)),
            Stage::Asked { at } | Stage::Sent { at, .. } => Some(Steady(at.0 + LONGEST_MS)),
        });
        ends.chain(go_on).min()
    }

    fn new_id(&mut self) -> String {
        self.count += 1;
        format!("c_{:016x}_{}", self.run, self.count)
    }

    fn add(&mut self, now: Steady, press: Press) {
        let id = self.new_id();
        self.entries.push(Entry {
            id,
            of: None,
            press,
            seen: QueueList::default(),
            made: now,
            stage: Stage::Queued,
            unwanted: false,
            not_here: false,
            repeated: false,
            early: None,
        });
    }

    /// Sends the next press, unless the one before it may still be answered soon.
    fn go_on(&mut self, now: Steady) -> Vec<Effect> {
        let waits = |entry: &Entry| matches!(entry.stage, Stage::Asked { at } if now.since(at) < PATIENCE_MS);
        if self.entries.iter().any(waits) {
            return Vec::new();
        }
        let next = self.entries.iter().position(|entry| entry.stage == Stage::Queued);
        if let Some(place) = next
            && matches!(self.entries[place].press, Press::Load { .. } | Press::Switch { .. })
        {
            // One without an answer until now was overtaken. A late grant of it must not win.
            let asked = self.entries.iter_mut().filter(|entry| matches!(entry.stage, Stage::Asked { .. }));
            asked.for_each(|entry| entry.unwanted = true);
        }
        let call = next.map(|place| {
            let entry = &mut self.entries[place];
            entry.stage = Stage::Asked { at: now };
            Effect::Call { id: entry.id.clone(), press: entry.press.clone() }
        });
        call.into_iter().collect()
    }

    fn finish(&mut self, place: usize, result: Result<(), String>, effects: &mut Vec<Effect>) {
        let entry = self.entries.remove(place);
        let device = match &entry.stage {
            Stage::Sent { device, .. } => device.clone(),
            _ => String::new(),
        };
        let notice = match result {
            Ok(()) => {
                let answered = |of| Effect::Answered { of, awaits: Awaits::FirstView };
                return effects.extend(entry.of.map(answered));
            }
            // A newer press took its place.
            Err(reason) if reason == "superseded" => {
                return effects.extend(over(entry.of, Outcome::GivenUp));
            }
            Err(reason) if reason == "no_answer" => Notice::DidNotRespond { device },
            Err(reason) => Notice::CouldNot { device, reason },
        };
        effects.extend(failed(&entry, notice));
    }
}

/// Nobody is told of one that is not wanted any more.
fn failed(entry: &Entry, notice: Notice) -> Vec<Effect> {
    let (told, outcome) = if entry.unwanted {
        (None, Outcome::GivenUp)
    } else {
        (Some(Effect::Notify(notice)), Outcome::Failed)
    };
    told.into_iter().chain(over(entry.of, outcome)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::edit::{Place, Songs};

    fn list(songs: &str) -> Vec<String> {
        songs.chars().map(String::from).collect()
    }

    /// Of the queue in `answer`.
    fn seen(songs: &str) -> QueueList {
        QueueList { queue_id: "q_1".into(), items: list(songs) }
    }

    /// Segno carried it out, and the queue has these songs now.
    fn done(songs: &str) -> Result<CommandAnswer, Failure> {
        let mut answer = answer("applied")?;
        answer.queue.as_mut().unwrap().items = list(songs);
        Ok(answer)
    }

    fn answer(outcome: &str) -> Result<CommandAnswer, Failure> {
        let json = serde_json::json!({
            "outcome": outcome, "target": { "deviceId": "d_phone", "deviceName": "Pixel" },
            "lease": { "leaseId": "ls_1", "deviceId": "d", "renewMs": 30000 },
            "queue": { "id": "q_1", "currentIndex": 0, "positionMs": 0, "positionMsAt": 0, "version": 1 },
        });
        Ok(serde_json::from_value(json).unwrap())
    }

    /// The calls among the effects, as (id, press).
    fn calls(effects: &[Effect]) -> Vec<(String, Press)> {
        let call = |effect: &Effect| match effect {
            Effect::Call { id, press } => Some((id.clone(), press.clone())),
            _ => None,
        };
        effects.iter().filter_map(call).collect()
    }

    /// Presses, and gives the id of the one call that follows.
    fn press(lane: &mut Lane, now: u64, press: Press) -> String {
        let effects = lane.press(Steady(now), press.clone());
        let [(id, called)] = calls(&effects).try_into().unwrap();
        assert_eq!(called, press);
        id
    }

    fn granted(effects: &[Effect]) -> Option<bool> {
        effects.iter().find_map(|effect| match effect {
            Effect::Granted { wanted, .. } => Some(*wanted),
            _ => None,
        })
    }

    #[test]
    fn one_after_the_other_each_with_its_own_id() {
        let mut lane = Lane::new(1);
        let first = press(&mut lane, 0, Press::Next);
        assert_eq!(lane.press(Steady(10), Press::Next), []);
        let [(second, _)] = calls(&lane.answer(Steady(50), &first, answer("applied"))).try_into().unwrap();
        assert_ne!(first, second);
        assert_eq!(lane.answer(Steady(90), &second, answer("applied")), []);
        assert_eq!(lane.next_time(), None);
        assert_ne!(press(&mut Lane::new(2), 0, Press::Next), first, "nor used again by the next run");
    }

    #[test]
    fn a_missing_answer_holds_the_next_press_for_2_s_and_ends_after_10() {
        let mut lane = Lane::new(1);
        press(&mut lane, 0, Press::Next);
        assert_eq!(lane.press(Steady(100), Press::Next), []);
        assert_eq!(lane.next_time(), Some(Steady(2_000)));
        assert_eq!(calls(&lane.time(Steady(2_000), false)).len(), 1);
        assert_eq!(lane.next_time(), Some(Steady(10_000)));
        assert_eq!(lane.time(Steady(10_000), false), [Effect::Notify(Notice::SegnoDidNotAnswer)]);
        assert_eq!(lane.next_time(), Some(Steady(12_000)));
    }

    #[test]
    fn the_next_moment_is_never_in_the_past() {
        let mut lane = Lane::new(1);
        press(&mut lane, 0, Press::Next);
        lane.press(Steady(0), Press::Next);
        lane.press(Steady(0), Press::Next);
        lane.time(Steady(2_000), false);
        assert_eq!(lane.next_time(), Some(Steady(4_000)));
    }

    #[test]
    fn a_late_answer_to_an_overtaken_album_is_not_wanted() {
        let mut lane = Lane::new(1);
        let album = |id: &str| Press::Load { what: Load::Album(id.into()), index: 0, position_ms: 0 };
        let first = press(&mut lane, 0, album("al_1"));
        lane.press(Steady(500), album("al_2"));
        let [(second, _)] = calls(&lane.time(Steady(2_000), false)).try_into().unwrap();
        assert_eq!(granted(&lane.answer(Steady(2_200), &second, answer("play_here"))), Some(true));
        assert_eq!(granted(&lane.answer(Steady(2_500), &first, answer("play_here"))), Some(false));
    }

    #[test]
    fn a_picked_song_in_a_paused_queue_plays() {
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::Jump { index: 2, song_id: "so_3".into() });
        let [(_, next)] = calls(&lane.answer(Steady(9), &id, answer("applied"))).try_into().unwrap();
        assert_eq!(next, Press::Play);
    }

    #[test]
    fn a_broken_call_is_repeated_once_with_the_same_id() {
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::Next);
        let again = lane.answer(Steady(5), &id, Err(Failure::NoAnswer));
        assert_eq!(again, [Effect::Call { id: id.clone(), press: Press::Next }]);
        let ended = lane.answer(Steady(9), &id, Err(Failure::NoAnswer));
        assert_eq!(ended, [Effect::Notify(Notice::SegnoDidNotAnswer)]);
    }

    #[test]
    fn a_broken_call_is_not_repeated_after_a_newer_one() {
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::Next);
        lane.press(Steady(1), Press::Previous);
        lane.time(Steady(2_000), false);
        let ended = lane.answer(Steady(2_100), &id, Err(Failure::NoAnswer));
        assert_eq!(ended, [Effect::Notify(Notice::SegnoDidNotAnswer)]);
    }

    #[test]
    fn results_name_the_device() {
        let results = [
            (Ok(()), None),
            (Err("superseded"), None),
            (Err("no_answer"), Some(Notice::DidNotRespond { device: "Pixel".into() })),
            (
                Err("song_unavailable"),
                Some(Notice::CouldNot { device: "Pixel".into(), reason: "song_unavailable".into() }),
            ),
        ];
        for (result, notice) in results {
            let expected: Vec<_> = notice.map(Effect::Notify).into_iter().collect();
            let result = result.map_err(str::to_owned);
            let mut lane = Lane::new(1);
            let id = press(&mut lane, 0, Press::Play);
            assert_eq!(lane.answer(Steady(1), &id, answer("sent")), []);
            assert_eq!(lane.result(&id, result.clone(), false), expected);

            let id = press(&mut lane, 5, Press::Play);
            assert_eq!(lane.result(&id, result, false), [], "kept until the answer is there");
            assert_eq!(lane.answer(Steady(6), &id, answer("sent")), expected);
            assert_eq!(lane.next_time(), None);
        }
    }

    #[test]
    fn a_result_that_never_comes_names_the_device_too() {
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::Play);
        lane.answer(Steady(500), &id, answer("sent"));
        assert!(
            !calls(&lane.press(Steady(600), Press::Next)).is_empty(),
            "a passed-on press holds nothing up"
        );
        assert_eq!(
            lane.time(Steady(10_000), false),
            [Effect::Notify(Notice::DidNotRespond { device: "Pixel".into() })]
        );
    }

    #[test]
    fn a_refusal_is_told_and_the_next_press_goes_out() {
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::Next);
        lane.press(Steady(1), Press::Play);
        let effects = lane.answer(Steady(2), &id, Err(Failure::Refused(Code::EndOfQueue)));
        assert_eq!(effects[0], Effect::Notify(Notice::Refused(Code::EndOfQueue)));
        assert_eq!(calls(&effects).len(), 1);
    }

    #[test]
    fn an_insert_finds_its_place_again_once() {
        let songs = Songs::Ids(vec!["new".into()]);
        let insert = |list: &str, at| {
            Press::Edit(Edit::Insert {
                songs: songs.clone(),
                place: Place::new(&crate::machine::lane::tests::list(list), at),
            })
        };
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, insert("abc", 1));
        let again = lane.answer(Steady(1), &id, Err(Failure::Changed(seen("xabc"))));
        let [(new_id, called)] = calls(&again).try_into().unwrap();
        assert_eq!(called, insert("xabc", 2));
        assert_ne!(new_id, id);
        let ended = lane.answer(Steady(2), &new_id, Err(Failure::Changed(seen("abc"))));
        assert_eq!(ended, [Effect::Notify(Notice::QueueChanged)], "once is enough");

        let remove = Press::Edit(Edit::Remove { indices: vec![1], song_ids: list("b") });
        let id = press(&mut lane, 5, remove);
        let ended = lane.answer(Steady(6), &id, Err(Failure::Changed(seen("ac"))));
        assert_eq!(ended, [Effect::Notify(Notice::QueueChanged)]);
    }

    #[test]
    fn a_grant_is_wanted_unless_pause_followed_or_it_came_too_late() {
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::Play);
        assert_eq!(granted(&lane.answer(Steady(1), &id, answer("play_here"))), Some(true));

        let id = press(&mut lane, 10, Press::Play);
        lane.press(Steady(11), Press::Pause);
        assert_eq!(granted(&lane.answer(Steady(12), &id, answer("play_here"))), Some(false));

        let mut lane = Lane::new(2);
        let id = press(&mut lane, 0, Press::Play);
        lane.time(Steady(10_000), false);
        assert_eq!(granted(&lane.answer(Steady(10_100), &id, answer("play_here"))), Some(false));
    }

    #[test]
    fn a_device_started_after_the_pause_is_paused_again() {
        let mut lane = Lane::new(1);
        let play = press(&mut lane, 0, Press::Play);
        lane.press(Steady(100), Press::Pause);
        let [(pause, _)] = calls(&lane.time(Steady(2_000), false)).try_into().unwrap();
        lane.answer(Steady(2_100), &pause, answer("applied"));
        let effects = lane.answer(Steady(2_200), &play, answer("sent"));
        assert!(matches!(&calls(&effects)[..], [(id, Press::Pause)] if *id != pause));
    }

    #[test]
    fn a_pause_still_to_come_is_enough() {
        let mut lane = Lane::new(1);
        let play = press(&mut lane, 0, Press::Play);
        lane.press(Steady(100), Press::Pause);
        let [(pause, Press::Pause)] = &calls(&lane.answer(Steady(200), &play, answer("sent")))[..] else {
            panic!("the pause goes out")
        };
        assert_eq!(lane.answer(Steady(300), pause, answer("sent")), []);
    }

    /// The network hangs: no answer, and no error either.
    #[test]
    fn presses_that_waited_too_long_are_dropped_with_one_notice() {
        let mut lane = Lane::new(1);
        let mut effects = Vec::new();
        for _ in 0..8 {
            effects.extend(lane.press(Steady(0), Press::Next));
        }
        effects.extend(lane.press(Steady(0), Press::Pause));
        while let Some(due) = lane.next_time().filter(|due| due.0 <= 10_000) {
            effects.extend(lane.time(due, false));
        }
        let sent: Vec<_> = calls(&effects).into_iter().map(|(_, press)| press).collect();
        assert_eq!(sent.iter().filter(|press| **press == Press::Next).count(), 5);
        assert_eq!(sent.last(), Some(&Press::Pause), "music stops, however late");
        lane.pause_here();
        assert!(effects.iter().filter(|effect| matches!(effect, Effect::Notify(_))).count() <= 1);
    }

    /// Paused on two devices at once: the other one had written its own pause already, and confirms no other.
    #[test]
    fn a_pause_without_an_answer_is_no_fault_when_nothing_plays() {
        for (is_silent, told) in [(true, 0), (false, 1)] {
            for in_time in [true, false] {
                let mut lane = Lane::new(1);
                let id = press(&mut lane, 0, Press::Pause);
                lane.answer(Steady(1), &id, answer("sent"));
                let effects = if in_time {
                    lane.result(&id, Err("no_answer".into()), is_silent)
                } else {
                    lane.time(Steady(LONGEST_MS), is_silent)
                };
                assert_eq!(effects.len(), told, "{is_silent} {in_time}");
            }
        }
    }

    /// Removed right after something was added, so with the numbers from before. Segno refuses that and says how the list
    /// is now (§7.9.6).
    #[test]
    fn a_removal_finds_its_songs_again() {
        let mut lane = Lane::new(1);
        let edit = Edit::Remove { indices: vec![1], song_ids: list("b") };
        let [(id, _)] = calls(&lane.edit(Steady(0), edit, seen("abc"))).try_into().unwrap();
        let again = calls(&lane.answer(Steady(1), &id, Err(Failure::Changed(seen("xabc")))));
        let expected = Edit::Remove { indices: vec![2], song_ids: list("b") };
        assert_eq!(again.into_iter().map(|(_, press)| press).collect::<Vec<_>>(), [Press::Edit(expected)]);
    }

    /// Two songs at the end removed one after the other: the second one is past the end by then.
    #[test]
    fn an_edit_that_waited_is_made_for_the_new_list() {
        let mut lane = Lane::new(1);
        let remove = |index, song| Edit::Remove { indices: vec![index], song_ids: list(song) };
        let [(id, _)] = calls(&lane.edit(Steady(0), remove(2, "c"), seen("abcd"))).try_into().unwrap();
        assert_eq!(lane.edit(Steady(1), remove(3, "d"), seen("abcd")), []);
        let next = calls(&lane.answer(Steady(2), &id, done("abd")));
        assert_eq!(next[0].1, Press::Edit(remove(2, "d")));
    }

    /// Its two neighbours were removed just before. Segno does not know between which songs it was to go.
    #[test]
    fn a_waiting_move_whose_neighbours_are_gone_does_not_go_out() {
        let mut lane = Lane::new(1);
        let remove = Edit::Remove { indices: vec![2, 3], song_ids: list("cd") };
        let to_the_middle = Edit::Move { indices: vec![0], song_ids: list("a"), to: 2 };
        let [(id, _)] = calls(&lane.edit(Steady(0), remove, seen("abcdefg"))).try_into().unwrap();
        lane.edit(Steady(1), to_the_middle, seen("abcdefg"));
        let effects = lane.answer(Steady(2), &id, done("abefg"));
        assert_eq!(effects, [Effect::Notify(Notice::QueueChanged)]);
    }

    /// A new queue was started meanwhile. The same song in it is another one.
    #[test]
    fn an_edit_for_another_queue_does_nothing() {
        let other = QueueList { queue_id: "q_2".into(), items: list("xb") };
        let remove = || Edit::Remove { indices: vec![1], song_ids: list("b") };
        let changed = [Effect::Notify(Notice::QueueChanged)];
        let mut lane = Lane::new(1);
        let [(id, _)] = calls(&lane.edit(Steady(0), remove(), seen("ab"))).try_into().unwrap();
        assert_eq!(lane.answer(Steady(1), &id, Err(Failure::Changed(other))), changed);

        // It waited for the start of that queue.
        let id = press(&mut lane, 10, Press::New);
        assert_eq!(
            lane.edit(Steady(11), remove(), QueueList { queue_id: "q_0".into(), items: list("ab") }),
            []
        );
        assert_eq!(lane.answer(Steady(12), &id, done("xb")), changed);
    }

    #[test]
    fn songs_dropped_where_no_queue_is_get_into_the_new_one() {
        let insert = Edit::Insert { songs: Songs::Ids(list("a")), place: Place::new(&[], 0) };
        let mut lane = Lane::new(1);
        let id = press(&mut lane, 0, Press::New);
        assert_eq!(lane.edit(Steady(1), insert.clone(), QueueList::default()), []);
        let next = calls(&lane.answer(Steady(2), &id, done("")));
        assert_eq!(next[0].1, Press::Edit(insert));
    }

    #[test]
    fn a_pause_after_an_edit_does_not_hide_what_became_of_it() {
        let mut lane = Lane::new(1);
        let remove = Edit::Remove { indices: vec![1], song_ids: list("b") };
        let [(id, _)] = calls(&lane.edit(Steady(0), remove, seen("ab"))).try_into().unwrap();
        lane.pause_here();
        let effects = lane.answer(Steady(1), &id, Err(Failure::Refused(Code::UnknownItems)));
        assert_eq!(effects, [Effect::Notify(Notice::Refused(Code::UnknownItems))]);
    }
}
