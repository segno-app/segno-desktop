//! How a queue is shown: albums in it as blocks, everything else as single songs (REQ-QUE-02; §7.9.15).

use std::ops::Range;

/// So many consecutive songs of one album make a block.
const LEAST: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// These items are songs of one album, in any order.
    Album(Range<usize>),
    Song(usize),
}

/// `album_ids` as `Queue::album_ids`: a song without an album, or one that is gone, is never in a block.
pub fn parts(album_ids: &[Option<String>]) -> Vec<Part> {
    // Trimmed, and nothing for an empty one (§7.9.15).
    let ids: Vec<_> =
        album_ids.iter().map(|id| id.as_deref().map(str::trim).filter(|id| !id.is_empty())).collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for run in ids.chunk_by(|one, next| one.is_some() && one == next) {
        let items = start..start + run.len();
        start = items.end;
        if run.len() >= LEAST {
            parts.push(Part::Album(items));
        } else {
            parts.extend(items.map(Part::Song));
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_in_a_row_are_a_block() {
        let shown = |albums: &str| {
            let ids: Vec<_> = albums.chars().map(|id| (id != '-').then(|| id.to_string())).collect();
            parts(&ids)
        };
        assert_eq!(shown(""), []);
        assert_eq!(shown("aab"), [Part::Song(0), Part::Song(1), Part::Song(2)]);
        assert_eq!(shown("aaabb"), [Part::Album(0..3), Part::Song(3), Part::Song(4)]);
        // The same album twice with something in between makes two blocks.
        assert_eq!(shown("aaabaaaa"), [Part::Album(0..3), Part::Song(3), Part::Album(4..8)]);
        assert_eq!(parts(&["a", " a", "a "].map(|id| Some(id.into()))), [Part::Album(0..3)]);
        assert_eq!(parts(&["", " ", ""].map(|id| Some(id.into()))).len(), 3);
        assert_eq!(shown("---"), [Part::Song(0), Part::Song(1), Part::Song(2)]);
    }
}
