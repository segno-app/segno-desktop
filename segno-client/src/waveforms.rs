//! Waveforms of songs (REQ-BRW-13; §6.6). Segno computes them, some only when they are asked for.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use tokio::{
    sync::{Notify, Semaphore},
    time,
};

use crate::{
    http::{Error, Http},
    library::ReadError,
};

const BARS: usize = 200;
const VERSION: u32 = 2;
/// So many are remembered, the ones used last.
const KEPT: usize = 200;
const AT_ONCE: usize = 4;
/// So long after a question without an answer the next one comes by itself.
const AGAIN: Duration = Duration::from_secs(10);

/// How loud each of 200 equally long parts of a song is, from 0 to 1. The curve and the drawing are the app's.
#[derive(Debug, Clone, PartialEq)]
pub struct Waveform(pub Arc<[f32; BARS]>);

#[cfg(feature = "serialize")]
impl serde::Serialize for Waveform {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter())
    }
}

impl Waveform {
    /// `None`: it is not as §6.6 says.
    fn parse(blob: &[u8]) -> Option<Self> {
        let (words, []) = blob.as_chunks::<4>() else { return None };
        let [version, count, bars @ ..] = words else { return None };
        if u32::from_be_bytes(*version) != VERSION || u32::from_be_bytes(*count) as usize != BARS {
            return None;
        }
        let bars: &[[u8; 4]; BARS] = bars.try_into().ok()?;
        let bars = bars.map(f32::from_be_bytes);
        bars.iter().all(|bar| (0.0..=1.0).contains(bar)).then(|| Self(Arc::new(bars)))
    }
}

#[derive(Deserialize)]
struct Answer {
    items: HashMap<String, Item>,
    #[serde(default)]
    pending: Vec<String>,
    #[serde(default)]
    missing: Vec<String>,
}

#[derive(Deserialize)]
struct Item {
    data: String,
}

enum State {
    There(Waveform),
    Pending,
    Missing,
}

#[derive(Debug)]
pub struct Waveforms {
    gate: Semaphore,
    shared: Mutex<Shared>,
}

#[derive(Debug, Default)]
struct Shared {
    kept: Vec<(String, Waveform)>,
    /// How often they were forgotten. An answer that was asked for before that is not kept.
    clearings: u64,
    /// That of the last `library.changed`.
    generation: Option<String>,
    /// The songs that somebody waits for.
    waiting: Vec<(String, Weak<Notify>)>,
    signed_out: bool,
}

impl Shared {
    fn forget(&mut self) {
        self.kept.clear();
        self.clearings += 1;
    }

    /// Those who wait for one of these songs ask again.
    fn wake(&mut self, is_meant: impl Fn(&str) -> bool) {
        self.waiting.retain(|(song_id, waiting)| {
            let Some(waiting) = waiting.upgrade() else { return false };
            if is_meant(song_id) {
                waiting.notify_one();
            }
            true
        });
    }
}

impl Waveforms {
    pub fn new() -> Self {
        Self { gate: Semaphore::new(AT_ONCE), shared: Mutex::default() }
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `library.changed` also comes for plays and ratings. Only with a new generation can a song have another file.
    pub fn library_changed(&self, generation: Option<&str>) {
        let mut shared = self.shared();
        if generation.is_none() || generation != shared.generation.as_deref() {
            shared.generation = generation.map(str::to_owned);
            shared.forget();
        }
        shared.wake(|_| true);
    }

    pub fn missed_events(&self) {
        self.library_changed(None);
    }

    pub fn ready(&self, song_ids: &[String]) {
        self.shared().wake(|waiting| song_ids.iter().any(|id| id == waiting));
    }

    /// After a new connection, and now and then without one.
    pub fn ask_again(&self) {
        self.shared().wake(|_| true);
    }

    /// No more events come, so nobody waits any longer.
    pub fn signed_out(&self) {
        let mut shared = self.shared();
        shared.signed_out = true;
        shared.wake(|_| true);
    }

    /// Waits until Segno has computed it. `None`: Segno has none.
    pub async fn read(&self, http: &Http, song_id: &str) -> Result<Option<Waveform>, Error> {
        let mut is_pending = false;
        // Before the first question, so that no event is lost between that and the answer.
        let wakes = Arc::new(Notify::new());
        self.shared().waiting.push((song_id.into(), Arc::downgrade(&wakes)));
        loop {
            match self.ask(http, song_id).await {
                // It may have been the question after the last event.
                Err(error) if is_pending && ReadError::is_no_answer(&error) => {
                    let _ = time::timeout(AGAIN, wakes.notified()).await;
                    continue;
                }
                Err(error) => return Err(error),
                Ok(State::There(waveform)) => return Ok(Some(waveform)),
                Ok(State::Missing) => return Ok(None),
                Ok(State::Pending) => is_pending = true,
            }
            wakes.notified().await;
        }
    }

    async fn ask(&self, http: &Http, song_id: &str) -> Result<State, Error> {
        // Closed gates cannot happen, and an open one is no reason to fail.
        let _turn = self.gate.acquire().await;
        let clearings = {
            let mut shared = self.shared();
            if shared.signed_out {
                return Err(Error::Unexpected("no waveform after the sign-out".into()));
            }
            if let Some(index) = shared.kept.iter().position(|(id, _)| id == song_id) {
                let kept = shared.kept.remove(index);
                let waveform = kept.1.clone();
                shared.kept.push(kept);
                return Ok(State::There(waveform));
            }
            shared.clearings
        };
        let question = serde_json::json!({ "songIds": [song_id] });
        let answer: Answer = http.post("batch/waveforms", &question).await?;
        let is_named = |ids: &[String]| ids.iter().any(|id| id == song_id);
        let Some(item) = answer.items.get(song_id) else {
            return match () {
                () if is_named(&answer.pending) => Ok(State::Pending),
                () if is_named(&answer.missing) => Ok(State::Missing),
                () => Err(Error::Unexpected("an answer without the song".into())),
            };
        };
        let waveform = STANDARD.decode(&item.data).ok().and_then(|blob| Waveform::parse(&blob));
        let waveform = waveform.ok_or_else(|| Error::Unexpected("not a waveform".into()))?;
        let mut shared = self.shared();
        if shared.clearings == clearings {
            shared.kept.retain(|(id, _)| id != song_id);
            shared.kept.push((song_id.into(), waveform.clone()));
            let too_many = shared.kept.len().saturating_sub(KEPT);
            shared.kept.drain(..too_many);
        }
        Ok(State::There(waveform))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(version: u32, count: u32, bars: &[f32]) -> Vec<u8> {
        let head = [version, count].map(u32::to_be_bytes);
        head.into_iter().chain(bars.iter().map(|bar| bar.to_be_bytes())).flatten().collect()
    }

    /// REQ-BRW-13
    #[test]
    fn only_a_waveform_of_the_contract_is_taken() {
        let mut bars = [0.5; BARS];
        (bars[0], bars[199]) = (0.0, 1.0);
        let good = blob(2, 200, &bars);
        assert_eq!(good.len(), 808);
        assert_eq!(Waveform::parse(&good), Some(Waveform(Arc::new(bars))));

        assert_eq!(Waveform::parse(&[]), None);
        assert_eq!(Waveform::parse(&good[..807]), None);
        assert_eq!(Waveform::parse(&[&good[..], &[0]].concat()), None);
        assert_eq!(Waveform::parse(&[&good[..], &[0; 4]].concat()), None);
        assert_eq!(Waveform::parse(&blob(1, 200, &bars)), None);
        assert_eq!(Waveform::parse(&blob(2, 199, &bars)), None);
        assert_eq!(Waveform::parse(&blob(2, 199, &bars[1..])), None);
        for wrong in [1.01, -0.01, f32::NAN, f32::INFINITY] {
            bars[7] = wrong;
            assert_eq!(Waveform::parse(&blob(2, 200, &bars)), None, "{wrong}");
        }
    }

    #[cfg(feature = "serialize")]
    #[test]
    fn a_waveform_is_written_as_a_list_of_numbers() {
        let mut bars = [0.5; BARS];
        bars[199] = 1.0;
        let written = serde_json::to_value(Waveform(Arc::new(bars))).unwrap();
        assert_eq!(written, serde_json::json!(bars.to_vec()));
    }
}
