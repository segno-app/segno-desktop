//! Changes to the live queue (REQ-CON-10; §7.9.6). Each names the songs it expects, so that nothing else is moved or
//! removed when the list changed meanwhile.

use std::ops::Range;

use super::lane::ArtistOrder;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Append(Songs),
    PlayNext(Songs),
    Insert {
        songs: Songs,
        place: Place,
    },
    /// `song_ids` are the songs at `indices`.
    Remove {
        indices: Vec<usize>,
        song_ids: Vec<String>,
    },
    /// Moves the songs as one block, so that the first one ends up at index `to`.
    Move {
        indices: Vec<usize>,
        song_ids: Vec<String>,
        to: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Songs {
    Ids(Vec<String>),
    Artist {
        id: String,
        order: ArtistOrder,
        shuffle: bool,
    },
    /// Of this one and the next two the songs are read first, see `Adding`.
    Album(String),
    /// Songs without a disc are on the first one.
    Disc {
        album_id: String,
        number: u32,
    },
    Playlist(String),
}

impl Songs {
    pub fn is_read_first(&self) -> bool {
        matches!(self, Self::Album(_) | Self::Disc { .. } | Self::Playlist(_))
    }
}

/// A gap in the queue, as the user saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The index of the song after the gap.
    pub at: usize,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl Place {
    /// The gap before index `at` of this list.
    pub fn new(items: &[String], at: usize) -> Self {
        let at = at.min(items.len());
        Self {
            at,
            before: at.checked_sub(1).map(|index| items[index].clone()),
            after: items.get(at).cloned(),
        }
    }

    /// The same gap in a list that changed: between both neighbours, else at the one that is still there. Of several, the
    /// nearest. The end stays the end.
    pub(crate) fn find(&self, items: &[String]) -> Option<Self> {
        if self.after.is_none() {
            return Some(Self::new(items, items.len()));
        }
        let gaps: Vec<Self> = (0..=items.len()).map(|at| Self::new(items, at)).collect();
        let nearest = |fits: &dyn Fn(&Self) -> bool| {
            gaps.iter().filter(|gap| fits(gap)).min_by_key(|gap| gap.at.abs_diff(self.at)).cloned()
        };
        nearest(&|gap| gap.before == self.before && gap.after == self.after)
            .or_else(|| nearest(&|gap| gap.after == self.after))
            .or_else(|| nearest(&|gap| self.before.is_some() && gap.before == self.before))
    }
}

impl Edit {
    pub fn adds(&self) -> bool {
        self.songs().is_some()
    }

    /// What it adds.
    pub fn songs(&self) -> Option<&Songs> {
        match self {
            Self::Append(songs) | Self::PlayNext(songs) | Self::Insert { songs, .. } => Some(songs),
            Self::Remove { .. } | Self::Move { .. } => None,
        }
    }

    pub(super) fn set_songs(&mut self, new: Songs) {
        if let Self::Append(songs) | Self::PlayNext(songs) | Self::Insert { songs, .. } = self {
            *songs = new;
        }
    }

    /// It names songs or a gap of one queue. The others go to whatever queue is live.
    pub fn has_place(&self) -> bool {
        !matches!(self, Self::Append(_) | Self::PlayNext(_))
    }

    /// The same wish for the list as it is now, if it still makes sense there. `seen` is the list it was made for.
    pub fn again(&self, seen: &[String], items: &[String]) -> Option<Self> {
        match self {
            Self::Insert { songs, place } => {
                let is_seen = Place::new(seen, place.at) == *place;
                let place = if is_seen { gap(seen, place.at, items) } else { place.find(items) };
                place.map(|place| Self::Insert { songs: songs.clone(), place })
            }
            Self::Remove { indices, song_ids } => {
                let (indices, song_ids) = find(indices, song_ids, seen, items)?;
                Some(Self::Remove { indices, song_ids })
            }
            Self::Move { indices, song_ids, to } => {
                // Without the list it was made for, nobody knows the gap.
                let is_seen = indices.iter().zip(song_ids).all(|(index, id)| seen.get(*index) == Some(id));
                let rest = without(seen, indices);
                let (indices, song_ids) = find(indices, song_ids, seen, items).filter(|_| is_seen)?;
                let to = gap(&rest, *to, &without(items, &indices))?.at;
                Some(Self::Move { indices, song_ids, to })
            }
            Self::Append(_) | Self::PlayNext(_) => None,
        }
    }
}

fn without(items: &[String], indices: &[usize]) -> Vec<String> {
    let rest = items.iter().enumerate().filter(|(index, _)| !indices.contains(index));
    rest.map(|(_, id)| id.clone()).collect()
}

/// What two lists have in common: so many songs at the start, and so many of the others at the end.
struct Kept {
    start: usize,
    end: usize,
}

impl Kept {
    fn new(seen: &[String], items: &[String]) -> Self {
        let start = seen.iter().zip(items).take_while(|(one, other)| one == other).count();
        let rest = seen[start..].iter().rev().zip(items[start..].iter().rev());
        Self { start, end: rest.take_while(|(one, other)| one == other).count() }
    }
}

/// The gap before index `at` of the list `seen`, in the list as it is now.
fn gap(seen: &[String], at: usize, items: &[String]) -> Option<Place> {
    let kept = Kept::new(seen, items);
    if at < kept.start {
        Some(Place::new(items, at))
    } else if at > seen.len() - kept.end {
        Some(Place::new(items, at + items.len() - seen.len()))
    } else {
        Place::new(seen, at).find(items)
    }
}

/// Where these songs are now. What changed lies between the songs that both lists have at the start and at the end, and
/// only there one is looked for. Those that are gone are left out. `None` when all are, and when a song is there several
/// times and nobody can say which one was meant: that could be the one that plays.
fn find(
    indices: &[usize],
    song_ids: &[String],
    seen: &[String],
    items: &[String],
) -> Option<(Vec<usize>, Vec<String>)> {
    let kept = Kept::new(seen, items);
    let mut found: Vec<(usize, String)> = Vec::new();
    for (&index, id) in indices.iter().zip(song_ids) {
        let is_seen = seen.get(index) == Some(id);
        let at = if is_seen && index < kept.start {
            index
        } else if is_seen && index >= seen.len() - kept.end {
            index + items.len() - seen.len()
        } else {
            let (part, nth, count) = if is_seen {
                let alike = |part: Range<usize>| seen[part].iter().filter(|other| *other == id).count();
                let part = kept.start..items.len() - kept.end;
                (part, alike(kept.start..index), alike(kept.start..seen.len() - kept.end))
            } else {
                (0..items.len(), 0, 1)
            };
            let now: Vec<usize> = part.filter(|at| items[*at] == *id).collect();
            if now.is_empty() {
                continue;
            }
            *now.get(nth).filter(|_| now.len() == count)?
        };
        if found.iter().any(|(taken, _)| *taken == at) {
            return None;
        }
        found.push((at, id.clone()));
    }
    (!found.is_empty()).then(|| found.into_iter().unzip())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(songs: &str) -> Vec<String> {
        songs.chars().map(String::from).collect()
    }

    #[test]
    fn a_gap_is_found_again() {
        let cases = [
            ("abcd", 2, "xabcd", Some(3)), // something came before it
            ("abcd", 2, "abxcd", Some(3)), // something came into it: before the same song as before
            ("abcd", 2, "abxd", Some(2)),  // the song after it is gone
            ("abcd", 2, "xy", None),       // both are gone
            ("abcd", 0, "bcd", None),      // it was before the first song, which is gone
            ("abcd", 4, "abc", Some(3)),   // the end stays the end: the last song is gone
            ("abcd", 4, "abcdx", Some(5)), // and here something came after it
            ("", 0, "ab", Some(2)),        // and here there was nothing yet
            ("abab", 3, "ababx", Some(3)), // the nearest of two alike
        ];
        for (before, at, now, expected) in cases {
            let found = Place::new(&items(before), at).find(&items(now)).map(|place| place.at);
            assert_eq!(found, expected, "{before} at {at}, now {now}");
        }
    }

    /// Something was added just before, so the list is no longer the one that was on screen.
    #[test]
    fn songs_are_found_again() {
        let remove =
            |indices: &[usize], songs: &str| Edit::Remove { indices: indices.into(), song_ids: items(songs) };
        let cases = [
            (remove(&[1, 2], "bc"), "abcd", "xabcd", Some(remove(&[2, 3], "bc"))),
            (remove(&[1, 2], "bc"), "abcd", "abxcd", Some(remove(&[1, 3], "bc"))), // something came between them
            (remove(&[1, 2], "bc"), "abcd", "xacd", Some(remove(&[2], "c"))),      // one is gone already
            (remove(&[1], "b"), "abcd", "acd", None),
            (remove(&[2], "a"), "abab", "xabab", Some(remove(&[3], "a"))), // the second of two alike
        ];
        for (edit, seen, now, expected) in cases {
            assert_eq!(edit.again(&items(seen), &items(now)), expected, "{seen}, now {now}");
        }
    }

    #[test]
    fn a_moved_song_goes_between_the_same_neighbours() {
        let moved = |index: usize, to: usize| Edit::Move { indices: vec![index], song_ids: items("d"), to };
        let cases = [
            ("abcd", 3, 1, "xyabcd", Some((5, 3))), // between a and b
            ("abcd", 3, 0, "xyabcd", Some((5, 2))), // before a, which is no longer the first
            ("dabc", 0, 3, "dabcx", Some((0, 4))),  // the end stays the end
            ("abcd", 3, 1, "xyd", None),            // both neighbours are gone
            ("abcd", 2, 1, "xabcd", None),          // it was not made for that list
        ];
        for (seen, index, to, now, expected) in cases {
            let again = moved(index, to).again(&items(seen), &items(now));
            assert_eq!(again, expected.map(|(index, to)| moved(index, to)), "{seen}, now {now}");
        }
    }

    /// The same song twice: what happened between the two lists says which one was meant.
    #[test]
    fn of_two_alike_the_one_that_was_meant_is_found() {
        let cases = [
            ("abcad", 3, "axyzbcad", Some(6)), // three songs were put after the first one, which plays
            ("abab", 2, "xabab", Some(3)),
            ("abab", 1, "aab", None), // removed elsewhere already, and the other one is to stay
            ("abab", 3, "aab", Some(2)),
            ("cabad", 3, "abadc", Some(2)), // c moved to the end: the second one is still the second one
            ("xabay", 3, "zaz", None),      // one of the two is gone, and nobody knows which
        ];
        let all: Vec<_> = cases
            .iter()
            .map(|(seen, index, now, _)| {
                let (seen, now) = (items(seen), items(now));
                let edit = Edit::Remove { indices: vec![*index], song_ids: vec![seen[*index].clone()] };
                match edit.again(&seen, &now) {
                    Some(Edit::Remove { indices, .. }) => Some(indices[0]),
                    _ => None,
                }
            })
            .collect();
        assert_eq!(all, cases.map(|case| case.3));
    }

    /// The edit was made for a list that nobody remembers.
    #[test]
    fn without_its_list_only_a_song_that_is_there_once_is_removed() {
        let edit = Edit::Remove { indices: vec![3], song_ids: items("a") };
        assert_eq!(
            edit.again(&items("xyz"), &items("bac")),
            Some(Edit::Remove { indices: vec![1], song_ids: items("a") })
        );
        assert_eq!(edit.again(&items("xyz"), &items("abac")), None);
    }

    /// Another device put songs in front, and the list has two alike.
    #[test]
    fn an_insert_goes_to_the_gap_that_was_meant() {
        let insert = |list: &str, at| Edit::Insert {
            songs: Songs::Ids(items("n")),
            place: Place::new(&items(list), at),
        };
        for (seen, at, now, to) in
            [("abab", 1, "xyabab", 3), ("abab", 3, "ababx", 3), ("abab", 4, "xabab", 5)]
        {
            assert_eq!(
                insert(seen, at).again(&items(seen), &items(now)),
                Some(insert(now, to)),
                "{seen}, {now}"
            );
        }
    }

    #[test]
    fn a_gap_between_two_that_are_there_twice_is_found() {
        let edit = Edit::Move { indices: vec![4], song_ids: items("c"), to: 3 };
        let again = edit.again(&items("ababc"), &items("xyababc"));
        assert_eq!(again, Some(Edit::Move { indices: vec![6], song_ids: items("c"), to: 5 }));
    }
}
