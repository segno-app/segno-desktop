//! The queue's list on the computer that plays it: what comes next, and how loud it is (§7.9.15).

use crate::api::{Queue, QueueState, QueueWithSongs, Repeat, ReplayGain};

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

const FALLBACK: Gain = Gain { db: -9.0, source: GainSource::None };
const LARGEST_DB: f64 = 150.0;
const AT_ONCE_MS: u64 = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub items: Vec<Item>,
    pub repeat: Repeat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub song_id: String,
    album_id: Option<String>,
    /// `None` when the song is gone from the library or hidden. It is skipped (§7.2).
    song: Option<Song>,
}

#[derive(Debug, Clone, PartialEq)]
struct Song {
    title: String,
    duration_ms: u64,
    gain: ReplayGain,
    suffix: Option<String>,
}

impl List {
    pub fn new(answer: &QueueWithSongs) -> Self {
        let queue = &answer.queue;
        let item = |(index, song_id): (usize, &String)| {
            let song = answer.songs.get(song_id);
            let album = queue.album_ids.get(index).and_then(Option::as_deref).map(str::trim);
            Item {
                song_id: song_id.clone(),
                album_id: album.filter(|id| !id.is_empty()).map(str::to_owned),
                song: song.map(|song| Song {
                    title: song.title.clone(),
                    duration_ms: song.duration_ms,
                    gain: song.replay_gain,
                    suffix: song.file.suffix.clone(),
                }),
            }
        };
        Self { items: queue.items.iter().enumerate().map(item).collect(), repeat: queue.repeat }
    }

    pub fn is_same(&self, queue: &Queue) -> bool {
        self.items.iter().map(|item| &item.song_id).eq(&queue.items) && self.repeat == queue.repeat
    }

    pub fn song_id(&self, index: usize) -> Option<&str> {
        self.items.get(index).map(|item| item.song_id.as_str())
    }

    /// `None` when Segno does not know it.
    pub fn suffix(&self, index: usize) -> Option<&str> {
        self.items.get(index)?.song.as_ref()?.suffix.as_deref()
    }

    /// 0 when Segno does not know it.
    pub fn duration_ms(&self, index: usize) -> u64 {
        self.items.get(index).and_then(|item| item.song.as_ref()).map_or(0, |song| song.duration_ms)
    }

    pub fn title(&self, index: usize) -> &str {
        self.items.get(index).and_then(|item| item.song.as_ref()).map_or("", |song| &song.title)
    }

    /// So short that a player may say it played nothing, although it did.
    pub fn is_over_at_once(&self, index: usize) -> bool {
        (1..=AT_ONCE_MS).contains(&self.duration_ms(index))
    }

    /// This song, or the next one that is there.
    pub fn from(&self, index: usize) -> Option<usize> {
        (index..self.items.len()).find(|index| self.is_there(*index)).or_else(|| match self.repeat {
            Repeat::All => (0..index.min(self.items.len())).find(|index| self.is_there(*index)),
            _ => None,
        })
    }

    /// What follows when the user presses Next.
    pub fn next(&self, index: usize) -> Option<usize> {
        self.from(index + 1).or_else(|| (self.repeat == Repeat::All && self.is_there(index)).then_some(index))
    }

    /// What follows when the song ends by itself.
    pub fn following(&self, index: usize) -> Option<usize> {
        if self.repeat == Repeat::One && self.is_there(index) { Some(index) } else { self.next(index) }
    }

    pub fn previous(&self, index: usize) -> Option<usize> {
        (0..index.min(self.items.len())).rev().find(|index| self.is_there(*index))
    }

    /// The copy of the song nearest to the index.
    pub fn nearest(&self, song_id: &str, index: usize) -> Option<usize> {
        let copies = (0..self.items.len()).filter(|copy| self.items[*copy].song_id == song_id);
        copies.min_by_key(|copy| copy.abs_diff(index))
    }

    /// The ReplayGain rule, with album gain inside a run of at least two songs of one album.
    pub fn gain(&self, index: usize) -> Gain {
        let Some(gain) = self.items.get(index).and_then(|item| item.song.as_ref()).map(|song| song.gain)
        else {
            return FALLBACK;
        };
        let album = |index: Option<usize>| self.items.get(index?).and_then(|item| item.album_id.as_deref());
        let own = album(Some(index));
        let in_run = own.is_some() && (own == album(index.checked_sub(1)) || own == album(Some(index + 1)));
        let finite = |value: Option<f64>| value.filter(|value| value.is_finite());
        let (db, peak, source) = match finite(gain.album_gain_db).filter(|_| in_run) {
            Some(db) => (Some(db), gain.album_peak, GainSource::Album),
            None => (finite(gain.track_gain_db), gain.track_peak, GainSource::Song),
        };
        let Some(db) = db else { return FALLBACK };
        let limit =
            finite(peak).filter(|peak| *peak > 0.0).map_or(f64::INFINITY, |peak| -20.0 * peak.log10());
        Gain { db: db.min(limit).clamp(-LARGEST_DB, LARGEST_DB), source }
    }

    fn is_there(&self, index: usize) -> bool {
        self.items.get(index).is_some_and(|item| item.song.is_some())
    }
}

pub fn is_playing(queue: &Queue) -> bool {
    queue.state == QueueState::Playing
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// One letter per song; the album is the letter's case-insensitive neighbour group given in `albums`. A `-` in
    /// `albums` makes the song a missing one.
    pub fn answer(songs: &str, albums: &str, more: serde_json::Value) -> QueueWithSongs {
        let ids: Vec<String> = songs.chars().map(String::from).collect();
        let there = |index: &usize| albums.chars().nth(*index) != Some('-');
        let album_ids: Vec<Option<String>> = (0..ids.len())
            .map(|index| albums.chars().nth(index).filter(|_| there(&index)).map(String::from))
            .collect();
        let songs: serde_json::Map<String, serde_json::Value> = (0..ids.len())
            .filter(there)
            .map(|index| {
                (
                    ids[index].clone(),
                    serde_json::json!({ "id": ids[index], "title": ids[index], "durationMs": 200_000 }),
                )
            })
            .collect();
        let mut json = serde_json::json!({ "id": "q_1", "items": ids, "albumIds": album_ids, "currentIndex": 0,
            "positionMs": 0, "positionMsAt": 0, "version": 1, "songs": songs });
        if let (Some(json), serde_json::Value::Object(more)) = (json.as_object_mut(), more) {
            json.extend(more);
        }
        serde_json::from_value(json).unwrap()
    }

    fn list(albums: &str, repeat: &str) -> List {
        List::new(&answer(&"abcdefgh"[..albums.len()], albums, serde_json::json!({ "repeat": repeat })))
    }

    #[test]
    fn what_follows() {
        // (albums, repeat, index, next, following, previous)
        let cases = [
            ("xxx", "off", 0, Some(1), Some(1), None),
            ("xxx", "off", 2, None, None, Some(1)),
            ("xxx", "all", 2, Some(0), Some(0), Some(1)),
            ("xxx", "one", 2, None, Some(2), Some(1)),
            ("x-x", "off", 0, Some(2), Some(2), None),
            ("x-x", "off", 2, None, None, Some(0)),
            ("-x-", "all", 1, Some(1), Some(1), None),
            ("--", "all", 0, None, None, None),
        ];
        for (albums, repeat, index, next, following, previous) in cases {
            let list = list(albums, repeat);
            let found = (list.next(index), list.following(index), list.previous(index));
            assert_eq!(found, (next, following, previous), "{albums} {repeat} {index}");
        }
        assert_eq!(
            (list("-x", "off").from(0), list("x-", "off").from(1), list("x-", "all").from(1)),
            (Some(1), None, Some(0))
        );
    }

    /// REQ-SND-01: the player hears which format it gets, or that nobody knows.
    #[test]
    fn the_file_type() {
        let mut answer = answer("abc", "xx-", serde_json::json!({}));
        answer.songs.get_mut("a").unwrap().file.suffix = Some("opus".into());
        let list = List::new(&answer);
        let found = [0, 1, 2, 3].map(|index| list.suffix(index));
        assert_eq!(found, [Some("opus"), None, None, None]);
    }

    #[test]
    fn gain() {
        let gain = |album: Option<f64>, album_peak, track: Option<f64>, track_peak| ReplayGain {
            album_gain_db: album,
            album_peak,
            track_gain_db: track,
            track_peak,
        };
        let of = |albums: &str, index: usize, gain: ReplayGain| {
            let mut list = list(albums, "off");
            for item in &mut list.items {
                item.song.iter_mut().for_each(|song| song.gain = gain);
            }
            (list.gain(index).db * 100.0).round() / 100.0
        };
        let both = gain(Some(-6.0), Some(0.5), Some(-3.0), Some(0.5));
        assert_eq!((of("xx", 0, both), of("xx", 1, both)), (-6.0, -6.0), "in an album");
        assert_eq!((of("xyx", 0, both), of("x", 0, both)), (-3.0, -3.0), "a single song");
        assert_eq!(of("x-x", 0, both), -3.0, "a missing song ends the run");
        assert_eq!(of("xx", 0, gain(None, None, Some(-3.0), None)), -3.0);
        assert_eq!(
            of("x", 0, gain(None, None, Some(8.0), Some(0.5))),
            6.02,
            "the peak stays below full scale"
        );
        assert_eq!(of("x", 0, gain(None, None, Some(3.0), Some(0.0))), 3.0);
        assert_eq!(of("x", 0, gain(None, None, None, Some(1.0))), -9.0);
        assert_eq!(of("x", 0, gain(None, None, Some(-900.0), None)), -150.0);
        let source = |albums: &str, gain: ReplayGain| {
            let mut list = list(albums, "off");
            list.items.iter_mut().filter_map(|item| item.song.as_mut()).for_each(|song| song.gain = gain);
            list.gain(0).source
        };
        let sources = [source("xx", both), source("x", both), source("x", gain(None, None, None, None))];
        assert_eq!(sources, [GainSource::Album, GainSource::Song, GainSource::None]);
    }
}
