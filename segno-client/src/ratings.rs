//! An album's stars: shown at once, sent in order, and taken back when Segno does not take them (REQ-QUE-09).

use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Ratings(HashMap<String, Entry>);

/// An album whose rating is on its way.
#[derive(Debug)]
struct Entry {
    /// What Segno had last, as far as it is known here.
    known: u8,
    wanted: u8,
    sent: u8,
}

/// What came of a press or an answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub show: Option<u8>,
    pub send: Option<u8>,
    pub failed: bool,
}

impl Ratings {
    /// `was` is the rating the user saw.
    pub fn press(&mut self, album_id: &str, rating: u8, was: u8) -> Step {
        let rating = rating.min(5);
        if let Some(entry) = self.0.get_mut(album_id) {
            entry.wanted = rating;
            return Step { show: Some(rating), ..Step::default() };
        }
        self.0.insert(album_id.into(), Entry { known: was, wanted: rating, sent: rating });
        Step { show: Some(rating), send: Some(rating), failed: false }
    }

    /// `rating` is what Segno has now, or nothing when it did not take the change.
    pub fn answer(&mut self, album_id: &str, rating: Option<u8>) -> Step {
        let Some(entry) = self.0.get_mut(album_id) else { return Step::default() };
        entry.known = rating.unwrap_or(entry.known);
        if entry.wanted != entry.sent {
            entry.sent = entry.wanted;
            return Step { send: Some(entry.sent), ..Step::default() };
        }
        let known = entry.known;
        self.0.remove(album_id);
        Step { show: Some(known), send: None, failed: rating.is_none() }
    }

    /// A rating as Segno tells it to every device. What is on its way here comes later and wins.
    pub fn news(&mut self, album_id: &str, rating: u8) -> Option<u8> {
        match self.0.get_mut(album_id) {
            Some(entry) => {
                entry.known = rating;
                None
            }
            None => Some(rating),
        }
    }

    pub fn on_their_way(&self) -> bool {
        !self.0.is_empty()
    }

    /// The stars to show while a change is on its way.
    pub fn pending(&self, album_id: &str) -> Option<u8> {
        self.0.get(album_id).map(|entry| entry.wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(show: Option<u8>, send: Option<u8>, failed: bool) -> Step {
        Step { show, send, failed }
    }

    #[test]
    fn set_and_kept() {
        let mut ratings = Ratings::default();
        assert_eq!(ratings.press("a", 4, 0), step(Some(4), Some(4), false));
        assert_eq!(ratings.news("a", 4), None, "the echo of the own change");
        assert_eq!(ratings.answer("a", Some(4)), step(Some(4), None, false));
        assert_eq!((ratings.pending("a"), ratings.news("a", 2)), (None, Some(2)));
    }

    #[test]
    fn a_failed_change_goes_back() {
        let mut ratings = Ratings::default();
        ratings.press("a", 0, 3);
        assert_eq!(ratings.answer("a", None), step(Some(3), None, true));
        ratings.press("a", 5, 3);
        ratings.news("a", 1);
        assert_eq!(
            ratings.answer("a", None),
            step(Some(1), None, true),
            "to what another device set meanwhile"
        );
    }

    #[test]
    fn quick_presses_end_at_the_last_one() {
        let mut ratings = Ratings::default();
        ratings.press("a", 1, 0);
        assert_eq!(ratings.press("a", 2, 1), step(Some(2), None, false));
        ratings.press("a", 5, 2);
        assert_eq!(ratings.answer("a", Some(1)), step(None, Some(5), false));
        assert_eq!(ratings.pending("a"), Some(5));
        assert_eq!(ratings.answer("a", None), step(Some(1), None, true));
    }
}
