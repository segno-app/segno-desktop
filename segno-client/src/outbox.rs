//! Plays that Segno could not see wait here until it answers (REQ-PLY-12; §9.2).

use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    files::{Kept, plain},
    machine::Steady,
    player::StartId,
};

const LONGEST: SignedDuration = SignedDuration::from_hours(14 * 24);
const MOST: usize = 500;
/// Plays in one request, well below `limits.playsPerUpload` (§3.6).
const UPLOAD: usize = 100;
/// The wait after an upload that failed. It doubles each time.
const FIRST_WAIT_MS: u64 = 2_000;
const LONGEST_WAIT_MS: u64 = 600_000;
/// A play that Segno rejects so often by itself is given up.
const REJECTIONS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Play {
    /// Lets Segno notice a play that is sent twice.
    pub play_id: String,
    pub song_id: String,
    pub client_played_at: Timestamp,
    pub started_at: Timestamp,
    pub played_ms: u64,
    pub queue_id: String,
    /// It still plays, with this start. The next run finds it only after a crash, and then it is over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfinished: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Plays(#[serde(deserialize_with = "readable")] Vec<Play>);

/// A play that cannot be read, such as one of another version, costs only itself.
fn readable<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Play>, D::Error> {
    let plays = Vec::<serde_json::Value>::deserialize(from)?.into_iter();
    let read =
        |play| serde_json::from_value(play).inspect_err(|error| tracing::warn!(%error, "a waiting play"));
    Ok(plays.filter_map(|play| read(play).ok()).collect())
}

#[derive(Debug)]
pub struct Outbox {
    plays: Kept<Plays>,
    /// An upload is on its way.
    sending: bool,
    wait_ms: u64,
    again_at: Option<Steady>,
    /// Plays in the next request.
    size: usize,
    /// How often the first play was rejected by itself.
    rejections: u32,
}

impl Outbox {
    /// Plays belong to one account on one server.
    pub fn open(folder: &Path, server_id: &str, user_id: &str, now: Timestamp) -> Self {
        let name = format!("plays-{}-{}.json", plain(server_id), plain(user_id));
        let mut plays = Kept::<Plays>::open(folder.join(name));
        let kept = plays.value.0.len();
        plays.value.0.retain(|play| now.duration_since(play.client_played_at) <= LONGEST);
        dropped(kept - plays.value.0.len(), "older than 14 days");
        let mut outbox = Self {
            plays,
            sending: false,
            wait_ms: FIRST_WAIT_MS,
            again_at: None,
            size: UPLOAD,
            rejections: 0,
        };
        outbox.nothing_plays();
        outbox
    }

    /// Starts are counted anew, so whatever is unfinished is over.
    pub fn nothing_plays(&mut self) {
        self.plays.value.0.iter_mut().for_each(|play| play.unfinished = None);
    }

    /// What to send now. Whoever takes it says `done`, `failed` or `rejected` later.
    pub fn send(&mut self) -> Option<Vec<Play>> {
        if self.sending {
            return None;
        }
        let over = self.plays.value.0.iter().filter(|play| play.unfinished.is_none());
        let plays: Vec<_> = over.take(self.size).cloned().collect();
        if plays.is_empty() {
            return None;
        }
        (self.sending, self.again_at) = (true, None);
        Some(plays)
    }

    /// When a failed upload is due again.
    pub fn again_at(&self) -> Option<Steady> {
        self.again_at
    }

    /// Segno was reached and did not take the request with these plays. Smaller ones find the play it is about, so
    /// that the others do not wait behind it.
    pub fn rejected(&mut self, now: Steady, ids: &[String]) {
        if let [id] = ids {
            self.rejections += 1;
            if self.rejections >= REJECTIONS {
                tracing::warn!(id, "a play is given up, Segno does not take it");
                self.rejections = 0;
                self.plays.value.0.retain(|play| play.play_id != *id);
                self.plays.save();
            }
        } else {
            (self.size, self.wait_ms) = ((ids.len() / 2).max(1), FIRST_WAIT_MS);
        }
        self.failed(now);
    }

    pub fn failed(&mut self, now: Steady) {
        self.sending = false;
        self.again_at = Some(Steady(now.0 + self.wait_ms));
        self.wait_ms = (2 * self.wait_ms).min(LONGEST_WAIT_MS);
    }

    /// Keeps it until it is over (`add`) or Segno saw it (`forget`), in case the app dies before.
    pub fn add_unfinished(&mut self, start: StartId, play: Play) {
        self.add(start, Play { unfinished: Some(start.0), ..play });
    }

    pub fn forget(&mut self, start: StartId) {
        self.plays.value.0.retain(|play| play.unfinished != Some(start.0));
        self.plays.save();
    }

    pub fn add(&mut self, start: StartId, play: Play) {
        let plays = &mut self.plays.value.0;
        plays.retain(|play| play.unfinished != Some(start.0));
        plays.push(play);
        let over = plays.len().saturating_sub(MOST);
        plays.drain(..over);
        dropped(over, "more than 500 wait");
        self.plays.save();
    }

    /// Segno has judged these. Even a refused one is over.
    pub fn done(&mut self, ids: &[String]) {
        (self.sending, self.wait_ms, self.rejections) = (false, FIRST_WAIT_MS, 0);
        self.size = (2 * self.size).min(UPLOAD);
        self.plays.value.0.retain(|play| !ids.contains(&play.play_id));
        self.plays.save();
    }
}

fn dropped(plays: usize, why: &str) {
    if plays > 0 {
        tracing::warn!(plays, why, "waiting plays are dropped, Segno will not count them");
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::files::test_folder as folder;

    fn play(id: usize, at: Timestamp) -> Play {
        Play {
            play_id: format!("p{id}"),
            song_id: "so_1".into(),
            client_played_at: at,
            started_at: at,
            played_ms: 1,
            queue_id: "q".into(),
            unfinished: None,
        }
    }

    fn waiting(outbox: &Outbox) -> &[Play] {
        &outbox.plays.value.0
    }

    const NOW: Timestamp = Timestamp::constant(1_797_912_000, 0);

    #[test]
    fn plays_survive_and_belong_to_one_account() {
        let folder = folder("outbox-survive");
        let mut outbox = Outbox::open(&folder, "s/1", "u", NOW);
        outbox.add(StartId(0), play(1, NOW));
        outbox.add(StartId(0), play(2, NOW - LONGEST));
        assert_eq!(waiting(&Outbox::open(&folder, "s/1", "u", NOW)).len(), 2);
        let later = NOW + SignedDuration::from_secs(1);
        assert_eq!(waiting(&Outbox::open(&folder, "s/1", "u", later)), [play(1, NOW)], "14 days at most");
        assert_eq!(waiting(&Outbox::open(&folder, "s/1", "other", NOW)), []);
        outbox.done(&["p1".into(), "p2".into()]);
        assert_eq!(waiting(&Outbox::open(&folder, "s/1", "u", NOW)), []);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_failed_upload_waits_longer_each_time() {
        let folder = folder("outbox-again");
        let mut outbox = Outbox::open(&folder, "s", "u", NOW);
        assert_eq!(outbox.send(), None);
        outbox.add(StartId(0), play(1, NOW));
        let mut waits = Vec::new();
        for _ in 0..11 {
            assert_eq!(outbox.send().unwrap(), [play(1, NOW)]);
            assert_eq!((outbox.send(), outbox.again_at()), (None, None), "one at a time");
            outbox.failed(Steady(1_000));
            waits.push((outbox.again_at().unwrap().0 - 1_000) / 1_000);
        }
        assert_eq!(waits, [2, 4, 8, 16, 32, 64, 128, 256, 512, 600, 600]);
        outbox.send().unwrap();
        outbox.done(&["p1".into()]);
        assert_eq!((outbox.send(), outbox.again_at()), (None, None));
        outbox.add(StartId(0), play(2, NOW));
        outbox.send().unwrap();
        outbox.failed(Steady(0));
        assert_eq!(outbox.again_at(), Some(Steady(2_000)), "it starts over");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_rejected_play_does_not_hold_up_the_others() {
        let folder = folder("outbox-rejected");
        let mut outbox = Outbox::open(&folder, "s", "u", NOW);
        (0..250).for_each(|id| outbox.add(StartId(0), play(id, NOW)));
        let mut requests = 0;
        while let Some(plays) = outbox.send() {
            requests += 1;
            let ids: Vec<_> = plays.into_iter().map(|play| play.play_id).collect();
            if ids.iter().any(|id| id == "p30") {
                outbox.rejected(Steady(0), &ids)
            } else {
                outbox.done(&ids)
            }
            assert!(requests < 40, "it goes on forever");
        }
        assert_eq!(waiting(&outbox), []);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn no_answer_is_no_rejection() {
        let folder = folder("outbox-no-answer");
        let mut outbox = Outbox::open(&folder, "s", "u", NOW);
        outbox.add(StartId(0), play(1, NOW));
        for _ in 0..2 {
            outbox.send().unwrap();
            outbox.rejected(Steady(0), &["p1".into()]);
        }
        for _ in 0..20 {
            assert_eq!(outbox.send().unwrap(), [play(1, NOW)]);
            outbox.failed(Steady(0));
        }
        outbox.send().unwrap();
        outbox.rejected(Steady(0), &["p1".into()]);
        assert_eq!(outbox.send(), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_unfinished_play_waits_until_it_is_over() {
        let folder = folder("outbox-unfinished");
        let open = || Outbox::open(&folder, "s", "u", NOW);
        let mut outbox = open();
        outbox.add_unfinished(StartId(7), play(1, NOW));
        assert_eq!(outbox.send(), None, "Segno may still see it");
        assert_eq!(open().send().unwrap(), [play(1, NOW)], "after a crash it is over");
        outbox.add_unfinished(StartId(8), play(2, NOW));
        outbox.add(StartId(7), play(3, NOW));
        assert_eq!(outbox.send().unwrap(), [play(3, NOW)], "the whole play replaces it");
        outbox.forget(StartId(8));
        assert_eq!(waiting(&open()), [play(3, NOW)]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_unreadable_play_costs_only_itself() {
        let folder = folder("outbox-damaged");
        fs::create_dir_all(&folder).unwrap();
        let good = serde_json::to_string(&play(1, NOW)).unwrap();
        fs::write(folder.join("plays-s-u.json"), format!(r#"[{{"playId":7}},{good}]"#)).unwrap();
        assert_eq!(waiting(&Outbox::open(&folder, "s", "u", NOW)), [play(1, NOW)]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_the_newest_are_kept() {
        let folder = folder("outbox-most");
        let mut outbox = Outbox::open(&folder, "s", "u", NOW);
        outbox.plays.value.0 = (0..MOST).map(|id| play(id, NOW)).collect();
        outbox.add(StartId(0), play(MOST, NOW));
        assert_eq!((waiting(&outbox).len(), waiting(&outbox)[0].play_id.as_str()), (MOST, "p1"));
        fs::remove_dir_all(folder).unwrap();
    }
}
