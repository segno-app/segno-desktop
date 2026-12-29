//! The songs of the live queue, for showing it, whichever device plays (architecture §7).

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::api::{Queue, QueueWithSongs, Song};

pub type SongMap = HashMap<String, Arc<Song>>;

/// The most songs that are asked for by their ids. Segno takes at least this many, and the address stays short.
const MOST_IDS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    /// The queue with all its songs.
    Queue,
    /// These songs only (§5.2).
    Songs(Vec<String>),
}

#[derive(Debug)]
pub enum Answer {
    Queue(Box<QueueWithSongs>),
    Songs {
        asked: Vec<String>,
        songs: Vec<Song>,
    },
    /// This Segno is older than the reading by ids.
    TooOld,
    /// The next view asks again.
    None,
}

/// Decides what has to be read: nothing, as long as there is no song in the queue that nobody has read yet.
#[derive(Debug, Default)]
pub struct QueueSongs {
    known: Arc<SongMap>,
    /// The songs Segno did not deliver: they are gone from the library.
    missing: Vec<String>,
    reading: bool,
    /// The library changed since the songs were read: they may have other titles, be gone, or be there again.
    is_stale: bool,
    /// The reading under way is the one for `is_stale`.
    rereads: bool,
    is_too_old: bool,
}

impl QueueSongs {
    /// Looks up a song already fetched for the live queue.
    pub fn get(&self, song_id: &str) -> Option<&Arc<Song>> {
        self.known.get(song_id)
    }

    pub fn known(&self) -> &SongMap {
        &self.known
    }

    /// Segno may be another version now.
    pub fn connected(&mut self) {
        self.is_too_old = false;
    }

    /// Something in the library changed.
    pub fn changed(&mut self) {
        self.is_stale = !self.known.is_empty() || !self.missing.is_empty() || self.reading;
    }

    /// What is to be read now.
    pub fn needs(&mut self, queue: &Queue) -> Option<Read> {
        if self.reading {
            return None;
        }
        let is_new = |id: &&String| !self.known.contains_key(*id) && !self.missing.contains(id);
        let mut new: Vec<String> = queue.items.iter().filter(is_new).cloned().collect();
        if queue.items.is_empty() || (new.is_empty() && !self.is_stale) {
            return None;
        }
        self.reading = true;
        if std::mem::take(&mut self.is_stale) {
            self.rereads = true;
            return Some(Read::Queue);
        }
        // Of another queue than before everything is new, and the queue tells it at once, whatever the version.
        let is_other = new.len() == queue.items.len();
        new.sort_unstable();
        new.dedup();
        if is_other || self.is_too_old || new.len() > MOST_IDS {
            return Some(Read::Queue);
        }
        // Songs that have left the queue are not kept.
        let items: HashSet<&String> = queue.items.iter().collect();
        self.missing.retain(|id| items.contains(id));
        Arc::make_mut(&mut self.known).retain(|id, _| items.contains(id));
        Some(Read::Songs(new))
    }

    /// All songs there are now, if the answer brought any news, and those that are gone from the library. A song of the
    /// queue that is neither has not been read yet.
    pub fn read(&mut self, answer: Answer) -> Option<(Arc<SongMap>, Arc<[String]>)> {
        self.reading = false;
        let rereads = std::mem::take(&mut self.rereads);
        let with_id = |song: Song| (song.id.clone(), Arc::new(song));
        match answer {
            Answer::Queue(read) => {
                let QueueWithSongs { queue, songs } = *read;
                let missing = queue.items.into_iter().filter(|id| !songs.contains_key(id)).collect();
                let known = songs.into_values().map(with_id).collect();
                if rereads && self.missing == missing && *self.known == known {
                    return None;
                }
                (self.missing, self.known) = (missing, Arc::new(known));
            }
            Answer::Songs { asked, songs } => {
                let known = Arc::make_mut(&mut self.known);
                known.extend(songs.into_iter().map(with_id));
                self.missing.extend(asked.into_iter().filter(|id| !known.contains_key(id)));
            }
            Answer::TooOld => {
                self.is_too_old = true;
                return None;
            }
            Answer::None => {
                self.is_stale |= rereads;
                return None;
            }
        }
        Some((self.known.clone(), self.missing.as_slice().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::list_answer;

    fn queue(items: &str, missing: &str) -> QueueWithSongs {
        let albums: String =
            items.chars().map(|song| if missing.contains(song) { '-' } else { 'x' }).collect();
        list_answer(items, &albums, serde_json::json!({}))
    }

    fn ids(ids: &str) -> Option<Read> {
        Some(Read::Songs(ids.chars().map(String::from).collect()))
    }

    /// Answers what is needed for `items`. Gives what that was, and the songs known afterwards.
    fn offer(songs: &mut QueueSongs, items: &str, missing: &str) -> (Option<Read>, Option<String>) {
        let there = queue(items, missing);
        let read = songs.needs(&there.queue);
        assert_eq!(songs.needs(&there.queue).filter(|_| read.is_some()), None, "never twice at a time");
        let answer = match read.clone() {
            None => return (None, None),
            Some(Read::Queue) => Answer::Queue(Box::new(there)),
            Some(Read::Songs(asked)) => {
                let songs = asked.iter().filter_map(|id| there.songs.get(id).cloned()).collect();
                Answer::Songs { asked, songs }
            }
        };
        let shown = songs.read(answer).map(|(songs, _)| {
            let mut ids: Vec<_> = songs.keys().cloned().collect();
            ids.sort();
            ids.concat()
        });
        (read, shown)
    }

    #[test]
    fn only_new_songs_are_read() {
        let mut songs = QueueSongs::default();
        let mut offer = |items: &str, missing: &str| offer(&mut songs, items, missing);
        let known = |ids: &str| Some(ids.to_owned());
        assert_eq!(offer("abc", ""), (Some(Read::Queue), known("abc")));
        assert_eq!(offer("ca", ""), (None, None), "moved and removed");
        assert_eq!(offer("adbd", "b"), (ids("d"), known("abd")));
        assert_eq!(offer("aedf", "e"), (ids("ef"), known("adf")));
        assert_eq!(offer("eda", "e"), (None, None), "a missing song is not asked for again and again");
        assert_eq!(offer("g", ""), (Some(Read::Queue), known("g")), "another queue");
    }

    #[test]
    fn an_older_segno_is_asked_for_the_queue() {
        let mut songs = QueueSongs::default();
        offer(&mut songs, "ab", "");
        let there = queue("abc", "");
        assert_eq!(songs.needs(&there.queue), ids("c"));
        assert_eq!(songs.read(Answer::TooOld), None);
        assert_eq!(offer(&mut songs, "abc", ""), (Some(Read::Queue), Some("abc".into())));
        songs.connected();
        assert_eq!(offer(&mut songs, "abcd", ""), (ids("d"), Some("abcd".into())), "it may be newer now");
    }

    #[test]
    fn many_new_songs_are_read_with_the_queue() {
        let mut songs = QueueSongs::default();
        offer(&mut songs, "a", "");
        let mut there = queue("a", "").queue;
        there.items.extend((0..=MOST_IDS).map(|number| number.to_string()));
        assert_eq!(songs.needs(&there), Some(Read::Queue));
    }

    /// REQ-CON-04.
    #[test]
    fn a_changed_library_is_read_once_more() {
        let mut songs = QueueSongs::default();
        songs.changed();
        assert_eq!(offer(&mut songs, "ab", "b"), (Some(Read::Queue), Some("a".into())));
        assert_eq!(offer(&mut songs, "ab", "b"), (None, None));
        songs.changed();
        assert_eq!(offer(&mut songs, "ab", ""), (Some(Read::Queue), Some("ab".into())), "it is there again");
        songs.changed();
        assert!(songs.needs(&queue("ab", "").queue).is_some());
        assert_eq!(songs.read(Answer::None), None);
        assert_eq!(offer(&mut songs, "ab", ""), (Some(Read::Queue), None), "asked again, and nothing is new");
        assert_eq!(offer(&mut songs, "ab", ""), (None, None));
    }

    #[test]
    fn no_answer_is_asked_again() {
        let mut songs = QueueSongs::default();
        let there = queue("a", "");
        assert!(songs.needs(&there.queue).is_some());
        assert_eq!(songs.read(Answer::None), None);
        assert!(songs.needs(&there.queue).is_some());
    }
}
