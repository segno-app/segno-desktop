//! ReplayGain calculation for tracks in the live queue (§7.9.15).

use std::sync::Arc;

use segno_core::api::QueueEntry;

use crate::{api::ReplayGain, songs::SongMap};

/// How much louder or quieter a song is played, after the limit its peak sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gain {
    pub db: f64,
    pub source: GainSource,
}

/// Whose value it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GainSource {
    Album,
    Song,
    /// Segno has none.
    None,
}

pub const FALLBACK: Gain = Gain { db: -9.0, source: GainSource::None };
const LARGEST_DB: f64 = 150.0;

/// Computes the ReplayGain rule for `index` in `entries`, using album gain inside a run of at least two
/// consecutive songs from the same album.
pub fn gain_for(entries: &[QueueEntry], index: usize, songs: &SongMap) -> Gain {
    let Some(entry) = entries.get(index) else {
        return FALLBACK;
    };
    let Some(song) = songs.get(&entry.song_id) else {
        return FALLBACK;
    };
    let album = |idx: Option<usize>| {
        entries.get(idx?).and_then(|e| e.album_id.as_deref()).map(str::trim).filter(|id| !id.is_empty())
    };
    let own = album(Some(index));
    let in_run = own.is_some() && (own == album(index.checked_sub(1)) || own == album(Some(index + 1)));
    compute(song.replay_gain, in_run)
}

pub fn compute(gain: ReplayGain, in_run: bool) -> Gain {
    let finite = |value: Option<f64>| value.filter(|value| value.is_finite());
    let (db, peak, source) = match finite(gain.album_gain_db).filter(|_| in_run) {
        Some(db) => (Some(db), gain.album_peak, GainSource::Album),
        None => (finite(gain.track_gain_db), gain.track_peak, GainSource::Song),
    };
    let Some(db) = db else { return FALLBACK };
    let limit = finite(peak).filter(|peak| *peak > 0.0).map_or(f64::INFINITY, |peak| -20.0 * peak.log10());
    Gain { db: db.min(limit).clamp(-LARGEST_DB, LARGEST_DB), source }
}

/// Computes ReplayGain for an arbitrary song outside a known queue entry list (single-track fallback).
pub fn gain_for_song(song: Option<&Arc<crate::api::Song>>) -> Gain {
    match song {
        Some(song) => compute(song.replay_gain, false),
        None => FALLBACK,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::api::QueueWithSongs;

    /// One letter per song; the album is the letter's neighbour group given in `albums`. A `-` in `albums`
    /// makes the song a missing one.
    pub fn answer(songs: &str, albums: &str, more: serde_json::Value) -> QueueWithSongs {
        let ids: Vec<String> = songs.chars().map(String::from).collect();
        let there = |index: &usize| albums.chars().nth(*index) != Some('-');
        let entries: Vec<serde_json::Value> = (0..ids.len())
            .map(|index| {
                let album_id = albums.chars().nth(index).filter(|_| there(&index)).map(String::from);
                serde_json::json!({
                    "entryId": format!("e_{index}"),
                    "songId": ids[index],
                    "albumId": album_id,
                    "durationMs": 200_000,
                })
            })
            .collect();
        let songs_map: serde_json::Map<String, serde_json::Value> = (0..ids.len())
            .filter(there)
            .map(|index| {
                (
                    ids[index].clone(),
                    serde_json::json!({ "id": ids[index], "title": ids[index], "durationMs": 200_000 }),
                )
            })
            .collect();
        let mut json = serde_json::json!({
            "id": "q_1",
            "itemsVersion": 1,
            "entries": entries,
            "playback": { "entryId": "e_0", "songId": ids.first().cloned().unwrap_or_default(), "index": 0, "positionMs": 0, "playInstanceId": "pi_1" },
            "positionMsAt": 0,
            "state": "paused",
            "version": 1,
            "songs": songs_map,
        });
        if let (Some(json), serde_json::Value::Object(more)) = (json.as_object_mut(), more) {
            json.extend(more);
        }
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn gain_uses_album_in_runs_and_clamps_peaks() {
        let gain = |album: Option<f64>, album_peak, track: Option<f64>, track_peak| ReplayGain {
            album_gain_db: album,
            album_peak,
            track_gain_db: track,
            track_peak,
        };
        let both = gain(Some(-6.0), Some(0.5), Some(-3.0), Some(0.5));
        let make = |albums: &str, rg: ReplayGain| {
            let mut ans = answer(&"abcdefgh"[..albums.len()], albums, serde_json::json!({}));
            for song in ans.songs.values_mut() {
                song.replay_gain = rg;
            }
            let map: SongMap = ans.songs.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
            (ans.queue.entries, map)
        };
        let of = |albums: &str, index: usize, rg: ReplayGain| {
            let (entries, map) = make(albums, rg);
            (gain_for(&entries, index, &map).db * 100.0).round() / 100.0
        };
        assert_eq!((of("xx", 0, both), of("xx", 1, both)), (-6.0, -6.0), "in an album");
        assert_eq!((of("xyx", 0, both), of("x", 0, both)), (-3.0, -3.0), "a single song");
        assert_eq!(of("x-x", 0, both), -3.0, "a missing song ends the run");
        assert_eq!(of("xx", 0, gain(None, None, Some(-3.0), None)), -3.0);
        assert_eq!(of("x", 0, gain(None, None, Some(8.0), Some(0.5))), 6.02);
        assert_eq!(of("x", 0, gain(None, None, Some(3.0), Some(0.0))), 3.0);
        assert_eq!(of("x", 0, gain(None, None, None, Some(1.0))), -9.0);
        assert_eq!(of("x", 0, gain(None, None, Some(-900.0), None)), -150.0);
        let (entries, map) = make("xx", both);
        assert_eq!(gain_for(&entries, 0, &map).source, GainSource::Album);
        let (entries, map) = make("x", both);
        assert_eq!(gain_for(&entries, 0, &map).source, GainSource::Song);
        let (entries, map) = make("x", gain(None, None, None, None));
        assert_eq!(gain_for(&entries, 0, &map).source, GainSource::None);
    }
}
