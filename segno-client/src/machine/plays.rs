//! Which plays Segno could not see, by comparing what was heard here with what Segno was told (REQ-PLY-12; §7.9.13).

use super::{
    Steady,
    holder::{CallId, Cause},
};
use crate::player::StartId;

/// The write that follows a song may take so long before the play is judged without it.
const JUDGE_MS: u64 = 10_000;
/// The player's reports of its place are never this far from the clock, unless somebody seeks.
const SLACK_MS: u64 = 2_000;

/// What the outbox has to know about a play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It counts and Segno does not know, but it still plays. Kept only in case the app dies: Segno may yet see it
    /// and does not compare what it sees with what was uploaded before.
    Reached(UnseenPlay),
    /// It is over and Segno did not see it.
    Unseen(UnseenPlay),
    /// Segno saw it after it was `Reached`.
    Seen(StartId),
}

/// A play for the outbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnseenPlay {
    /// The same in every verdict about this play.
    pub start: StartId,
    pub song_id: String,
    pub queue_id: String,
    pub played_ms: u64,
    pub started: Steady,
    pub ended: Steady,
}

/// The song that plays.
#[derive(Debug)]
pub struct Current<'a> {
    pub start: StartId,
    pub song_id: &'a str,
    pub queue_id: &'a str,
    /// The lease it plays with. With another one Segno saw the end of what played before.
    pub lease_id: &'a str,
    pub duration_ms: u64,
    /// A write reaches Segno at least this often.
    pub renew_ms: u64,
    /// It goes on where it was left, which is the same play (§7.9.13).
    pub resumed: bool,
}

#[derive(Debug)]
struct Play {
    start: StartId,
    song_id: String,
    queue_id: String,
    lease_id: String,
    duration_ms: u64,
    renew_ms: u64,
    began: Steady,
    heard_ms: u64,
    /// The last report of the place.
    last: (Steady, Option<u64>),
    /// How much was heard before Segno began to count.
    counted_from: Option<u64>,
    /// How much was heard at the last write Segno confirmed.
    counted_to: u64,
    /// Heard before the song went on, and never told.
    missed_ms: u64,
    left: Option<Steady>,
    judged: bool,
    /// It was `Reached`, with this start.
    reached: Option<StartId>,
}

/// A write on its way: what Segno will know when it is confirmed.
#[derive(Debug)]
struct Mark {
    call: CallId,
    start: StartId,
    /// It tells Segno the start, with this cause.
    tells_start: Option<Cause>,
    at: Steady,
    heard_ms: u64,
}

#[derive(Debug, Default)]
pub struct Plays {
    plays: Vec<Play>,
    marks: Vec<Mark>,
    /// When the last write that Segno confirmed went out.
    told_at: Option<Steady>,
}

impl Plays {
    /// Compares with what plays now, after every event.
    pub fn follow(&mut self, now: Steady, current: Option<Current>) {
        let last = self.plays.last_mut();
        if let (Some(last), Some(current)) = (&last, &current)
            && last.left.is_none()
            && last.start == current.start
        {
            return;
        }
        if let Some(last) = last {
            let same = |current: &Current| {
                current.resumed && current.song_id == last.song_id && current.queue_id == last.queue_id
            };
            let resumed = current.as_ref().filter(|current| last.left.is_some() && same(current));
            if let Some(current) = resumed {
                if last.counted_from.is_some() {
                    let untold = last.heard_ms.saturating_sub(last.counted_to);
                    if last.lease_id == current.lease_id {
                        // The queue still played for Segno, which credits the time since the last write at this
                        // start, but only up to one renewal.
                        last.missed_ms += untold.saturating_sub(last.renew_ms + SLACK_MS);
                    } else {
                        last.missed_ms += untold;
                    }
                    last.counted_to = last.heard_ms;
                }
                (last.start, last.left, last.last) = (current.start, None, (now, None));
                last.lease_id = current.lease_id.into();
                return;
            }
            last.leave(now);
        }
        if let Some(current) = current {
            self.plays.push(Play {
                start: current.start,
                song_id: current.song_id.into(),
                queue_id: current.queue_id.into(),
                lease_id: current.lease_id.into(),
                duration_ms: current.duration_ms,
                renew_ms: current.renew_ms,
                began: now,
                heard_ms: 0,
                last: (now, None),
                counted_from: None,
                counted_to: 0,
                missed_ms: 0,
                left: None,
                judged: false,
                reached: None,
            });
        }
    }

    /// The player reports its place.
    pub fn at(&mut self, now: Steady, start: StartId, ms: u64) {
        if let Some(play) = self.plays.last_mut().filter(|play| play.start == start && play.left.is_none()) {
            let (then, before) = play.last;
            let steps = before.map_or(0, |before| ms.saturating_sub(before));
            if steps <= now.since(then) + SLACK_MS {
                play.heard_ms += steps;
            }
            play.last = (now, Some(ms));
        }
    }

    /// What was still playing at the last look.
    pub fn playing(&self) -> Option<StartId> {
        self.plays.last().filter(|play| play.left.is_none()).map(|play| play.start)
    }

    /// A write about this start goes out.
    pub fn sending(&mut self, now: Steady, call: CallId, start: StartId, tells_start: Option<Cause>) {
        if let Some(play) = self.plays.iter().rev().find(|play| play.start == start) {
            self.marks.push(Mark { call, start, tells_start, at: now, heard_ms: play.heard_until(now) });
        }
    }

    pub fn confirmed(&mut self, call: CallId) {
        if let Some(place) = self.marks.iter().position(|mark| mark.call == call) {
            self.confirm(place);
        }
    }

    /// Segno did not take this write.
    pub fn refused(&mut self, call: CallId) {
        self.marks.retain(|mark| mark.call != call);
    }

    /// A start that had no answer did arrive.
    pub fn arrived(&mut self, start: StartId) {
        if let Some(place) =
            self.marks.iter().rposition(|mark| mark.start == start && mark.tells_start.is_some())
        {
            self.confirm(place);
        }
    }

    fn confirm(&mut self, place: usize) {
        let mark = self.marks.remove(place);
        self.told_at = self.told_at.max(Some(mark.at));
        // Older ones say nothing new.
        self.marks.retain(|other| other.at > mark.at);
        let told = self.plays.iter().find(|play| play.start == mark.start);
        let told = told.map(|play| (play.song_id.clone(), play.lease_id.clone()));
        for play in &mut self.plays {
            if play.start == mark.start {
                if mark.tells_start.is_some() && play.counted_from.is_none() {
                    play.counted_from = Some(mark.heard_ms);
                }
                play.counted_to = play.counted_to.max(mark.heard_ms);
            } else if let Some(cause) = mark.tells_start
                && play.left.is_some()
                && let Some((song_id, lease_id)) = &told
                && *lease_id == play.lease_id
                && (cause != Cause::Resume || *song_id != play.song_id)
            {
                // With the next song Segno credits the rest of this one. Going on with the same song is none. A song
                // with another lease says nothing: Segno ended this one by itself, see `credited`.
                play.counted_to = play.heard_ms;
            }
        }
    }

    /// Segno ended the playing itself and credits the time since the last write, up to this much.
    pub fn credited(&mut self, now: Steady, longest_ms: u64) {
        if let Some(play) = self.plays.last_mut() {
            play.counted_to = play.heard_until(now).min(play.counted_to + longest_ms);
        }
    }

    /// Which plays Segno did not see, once that is certain. `settled` when no write is awaited any more.
    pub fn judge(&mut self, now: Steady, settled: bool) -> Vec<Verdict> {
        let mut verdicts = Vec::new();
        let marks = &self.marks;
        for play in self.plays.iter_mut().filter(|play| !play.judged) {
            let Some(left) = play.left else {
                verdicts.extend(play.still_plays(now, self.told_at));
                continue;
            };
            let all_told =
                play.counted_from.is_some() && play.counted_to >= play.heard_ms && play.missed_ms == 0;
            let over = now.since(left) >= JUDGE_MS
                || (settled && !marks.iter().any(|mark| mark.start == play.start));
            if !all_told && !over {
                continue;
            }
            let Some(limit) = limit(play.duration_ms).filter(|limit| play.heard_ms >= *limit) else {
                // Too short so far, but it may still go on.
                continue;
            };
            play.judged = true;
            if play.is_seen(limit) {
                verdicts.extend(play.reached.map(Verdict::Seen));
            } else {
                verdicts.push(Verdict::Unseen(play.unseen(left)));
            }
        }
        // The last one is kept, because it may go on.
        let last = self.plays.last().map(|play| play.start);
        self.plays.retain(|play| Some(play.start) == last || !play.is_done(now));
        verdicts
    }

    /// When `judge` can say more.
    pub fn next_time(&self, now: Steady) -> Option<Steady> {
        let waits = self.plays.iter().filter(|play| !play.judged);
        waits.filter_map(|play| Some(Steady(play.left?.0 + JUDGE_MS))).filter(|time| *time > now).min()
    }
}

impl Play {
    /// Segno was told enough of it to count it.
    fn is_seen(&self, limit: u64) -> bool {
        let before = self.counted_from.unwrap_or(self.heard_ms);
        self.counted_to.saturating_sub(before + self.missed_ms) >= limit
    }

    fn unseen(&self, ended: Steady) -> UnseenPlay {
        UnseenPlay {
            start: self.reached.unwrap_or(self.start),
            song_id: self.song_id.clone(),
            queue_id: self.queue_id.clone(),
            played_ms: self.heard_ms.min(self.duration_ms),
            // Segno may have counted from a write whose answer was lost, and finds the double by this time.
            started: self.began,
            ended,
        }
    }

    fn still_plays(&mut self, now: Steady, told_at: Option<Steady>) -> Option<Verdict> {
        let limit = limit(self.duration_ms).filter(|limit| self.heard_ms >= *limit)?;
        if self.is_seen(limit) {
            return self.reached.take().map(Verdict::Seen);
        }
        // While writes arrive, the next one tells Segno.
        let told = told_at.map_or(self.began, |told| told.max(self.began));
        if self.reached.is_some() || now.since(told) < self.renew_ms + JUDGE_MS {
            return None;
        }
        self.reached = Some(self.start);
        Some(Verdict::Reached(self.unseen(now)))
    }

    fn heard_until(&self, now: Steady) -> u64 {
        match self.last {
            (then, Some(_)) if self.left.is_none() => self.heard_ms + now.since(then).min(SLACK_MS),
            _ => self.heard_ms,
        }
    }

    fn leave(&mut self, now: Steady) {
        if self.left.is_none() {
            self.heard_ms = self.heard_until(now);
            self.left = Some(now);
        }
    }

    fn is_done(&self, now: Steady) -> bool {
        self.judged || self.left.is_some_and(|left| now.since(left) >= JUDGE_MS)
    }
}

/// Half the song or 4 minutes; nearly all of a song of 30 s or less. One without a known length never counts.
fn limit(duration_ms: u64) -> Option<u64> {
    match duration_ms {
        0 => None,
        1..=30_000 => Some(duration_ms * 9 / 10),
        _ => Some((duration_ms / 2).min(240_000)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONG: u64 = 200_000;

    struct Run {
        plays: Plays,
        now: Steady,
        calls: u64,
        place: u64,
        lease: &'static str,
    }

    impl Run {
        fn new() -> Self {
            Self { plays: Plays::default(), now: Steady(1_000), calls: 0, place: 0, lease: "ls_1" }
        }

        fn song(&mut self, start: u64, resumed: bool) {
            let song_id = if start < 10 { "a" } else { "b" };
            let start = StartId(start);
            self.plays.follow(
                self.now,
                Some(Current {
                    start,
                    song_id,
                    queue_id: "q",
                    lease_id: self.lease,
                    duration_ms: SONG,
                    renew_ms: 10_000,
                    resumed,
                }),
            );
            if !resumed {
                self.place = 0;
            }
            self.plays.at(self.now, start, self.place);
        }

        fn plays_for(&mut self, start: u64, ms: u64) {
            for _ in 0..ms / 1_000 {
                (self.now.0, self.place) = (self.now.0 + 1_000, self.place + 1_000);
                self.plays.at(self.now, StartId(start), self.place);
            }
        }

        fn write(&mut self, start: u64, tells_start: bool, arrives: bool) {
            self.calls += 1;
            let tells_start = tells_start.then_some(Cause::Auto);
            self.plays.sending(self.now, CallId(self.calls), StartId(start), tells_start);
            if arrives {
                self.plays.confirmed(CallId(self.calls));
            }
        }

        fn stop(&mut self) {
            self.plays.follow(self.now, None);
        }

        fn unseen(&mut self, settled: bool) -> Vec<u64> {
            let unseen = |verdict| match verdict {
                Verdict::Unseen(play) => Some(play.played_ms),
                Verdict::Reached(_) | Verdict::Seen(_) => None,
            };
            self.plays.judge(self.now, settled).into_iter().filter_map(unseen).collect()
        }
    }

    #[test]
    fn a_play_segno_followed_is_seen() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        run.plays_for(1, 150_000);
        run.song(11, false);
        run.write(11, true, true);
        assert_eq!(run.unseen(true), Vec::<u64>::new());
        run.now.0 += 20_000;
        assert_eq!(run.unseen(true), Vec::<u64>::new());
    }

    #[test]
    fn a_play_in_an_outage_is_not() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, false);
        run.plays_for(1, 150_000);
        run.song(11, false);
        run.write(11, true, false);
        assert_eq!(run.unseen(false), Vec::<u64>::new(), "a write may still arrive");
        run.now.0 += JUDGE_MS;
        assert_eq!(run.unseen(false), [150_000]);
        assert_eq!(run.unseen(true), Vec::<u64>::new(), "only once");
    }

    #[test]
    fn a_play_that_counts_in_an_outage_is_kept_before_it_is_over() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        run.plays_for(1, 99_000);
        assert_eq!(run.plays.judge(run.now, false), []);
        run.plays_for(1, 1_000);
        let [Verdict::Reached(reached)] = &run.plays.judge(run.now, false)[..] else { panic!("not kept") };
        assert_eq!((reached.start, reached.played_ms, reached.ended), (StartId(1), 100_000, run.now));
        run.plays_for(1, 10_000);
        assert_eq!(run.plays.judge(run.now, false), [], "only once");
        run.stop();
        let [Verdict::Unseen(unseen)] = &run.plays.judge(run.now, true)[..] else { panic!("not unseen") };
        assert_eq!((unseen.start, unseen.played_ms), (StartId(1), 110_000));
    }

    #[test]
    fn a_kept_play_that_segno_sees_after_all_is_forgotten() {
        for over in [false, true] {
            let mut run = Run::new();
            run.song(1, false);
            run.write(1, true, true);
            run.plays_for(1, 100_000);
            assert!(matches!(run.plays.judge(run.now, false)[..], [Verdict::Reached(_)]));
            run.write(1, false, true);
            if over {
                run.stop();
            }
            assert_eq!(run.plays.judge(run.now, over), [Verdict::Seen(StartId(1))]);
            run.stop();
            assert_eq!(run.plays.judge(run.now, true), []);
        }
    }

    #[test]
    fn nothing_is_kept_early_while_writes_arrive() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        for _ in 0..19 {
            run.plays_for(1, 10_000);
            assert_eq!(run.plays.judge(run.now, false), []);
            run.write(1, false, true);
        }
    }

    /// Segno heard of the start so late that the rest was too short for it.
    #[test]
    fn a_start_told_too_late_is_not_seen() {
        for (before, expected) in [(120_000, vec![200_000]), (90_000, vec![])] {
            let mut run = Run::new();
            run.song(1, false);
            run.write(1, true, false);
            run.plays_for(1, before);
            run.write(1, true, true);
            run.plays_for(1, SONG - before);
            run.song(11, false);
            run.write(11, true, true);
            assert_eq!(run.unseen(true), expected, "{before}");
        }
    }

    #[test]
    fn a_pause_and_going_on_is_one_play() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, false);
        run.plays_for(1, 60_000);
        run.stop();
        run.now.0 += 60_000;
        assert_eq!(run.unseen(true), Vec::<u64>::new());
        run.song(2, true);
        run.plays_for(2, 60_000);
        run.stop();
        assert_eq!(run.unseen(true), [120_000]);
        run.song(3, true);
        run.plays_for(3, 60_000);
        run.stop();
        assert_eq!(run.unseen(true), Vec::<u64>::new(), "it counted already");
    }

    #[test]
    fn a_short_try_does_not_settle_the_play() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        run.plays_for(1, 1_000);
        run.write(1, false, true);
        run.stop();
        assert_eq!(run.unseen(true), Vec::<u64>::new());
        run.song(2, true);
        run.plays_for(2, 150_000);
        run.stop();
        assert_eq!(run.unseen(true), [151_000]);
    }

    /// The other computer's refusal of a write leaves nothing to wait for.
    #[test]
    fn a_refused_write_settles_nothing() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        run.plays_for(1, 110_000);
        run.write(1, false, false);
        run.stop();
        assert_eq!(run.unseen(true), Vec::<u64>::new(), "it may still arrive");
        run.plays.refused(CallId(run.calls));
        assert_eq!(run.unseen(true), [110_000]);
    }

    #[test]
    fn what_was_never_told_stays_untold() {
        // With the same lease the queue plays on for Segno, which credits up to 12 s here when the song goes on.
        for (lease, silent, heard_after, unseen) in [
            ("ls_2", 10_000, 95_000, vec![105_000]),
            ("ls_1", 10_000, 95_000, vec![]),
            ("ls_1", 70_000, 60_000, vec![130_000]),
        ] {
            let mut run = Run::new();
            run.song(1, false);
            run.write(1, true, true);
            run.plays_for(1, silent);
            run.stop();
            run.lease = lease;
            run.song(2, true);
            run.write(2, true, true);
            run.plays_for(2, heard_after);
            run.write(2, false, true);
            run.stop();
            assert_eq!(run.unseen(true), unseen);
        }
    }

    #[test]
    fn two_starts_in_a_row_miss_a_silence_once() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        run.plays_for(1, 60_000);
        run.stop();
        run.song(2, true);
        run.write(2, true, false);
        run.plays_for(2, 2_000);
        run.stop();
        run.song(3, true);
        run.write(3, true, true);
        run.plays_for(3, 95_000);
        run.write(3, false, true);
        run.stop();
        assert!(run.unseen(true).is_empty());
    }

    #[test]
    fn a_seek_is_not_heard() {
        let mut run = Run::new();
        run.song(1, false);
        run.plays_for(1, 30_000);
        run.place = 190_000;
        run.plays_for(1, 10_000);
        run.stop();
        assert_eq!(run.unseen(true), Vec::<u64>::new());
    }

    #[test]
    fn segno_credits_the_end_it_made_itself() {
        let mut run = Run::new();
        run.song(1, false);
        run.write(1, true, true);
        run.plays_for(1, 80_000);
        run.write(1, false, true);
        run.plays_for(1, 25_000);
        run.stop();
        run.plays.credited(run.now, 32_000);
        assert_eq!(run.unseen(true), Vec::<u64>::new());
    }

    #[test]
    fn limits() {
        assert_eq!(
            [0, 20_000, 30_001, 900_000].map(limit),
            [None, Some(18_000), Some(15_000), Some(240_000)]
        );
    }

    /// Heartbeats fail for longer than the lease lives. Then the user starts another album.
    #[test]
    fn a_song_with_another_lease_does_not_tell_the_rest_of_the_last_one() {
        for (lease, is_seen) in [("ls_1", true), ("ls_2", false)] {
            let mut run = Run::new();
            run.song(1, false);
            run.write(1, true, true);
            run.plays_for(1, 110_000);
            let kept = run.plays.judge(run.now, false);
            assert!(matches!(kept[..], [Verdict::Reached(_)]), "{kept:?}");
            run.stop();
            run.now.0 += 1_000;
            run.lease = lease;
            run.song(11, false);
            run.calls += 1;
            run.plays.sending(run.now, CallId(run.calls), StartId(11), Some(Cause::Resume));
            run.plays.confirmed(CallId(run.calls));
            run.now.0 += JUDGE_MS;
            let verdicts = run.plays.judge(run.now, false);
            match is_seen {
                true => assert_eq!(verdicts, [Verdict::Seen(StartId(1))]),
                false => {
                    assert!(matches!(&verdicts[..], [Verdict::Unseen(play)] if play.played_ms == 110_000))
                }
            }
        }
    }
}
