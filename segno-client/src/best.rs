//! Which result of a search Enter opens (REQ-BRW-06).

use icu_normalizer::{ComposingNormalizer, DecomposingNormalizer};

use crate::library::{Found, FoundKind};

/// The kind whose first result fits `text` best. At a tie the artist goes before the album and the album before the
/// song. A song opens its album, so one without an album is left out.
pub fn best(text: &str, found: &Found) -> Option<FoundKind> {
    let text = plain(text);
    let song = found.songs.first().filter(|song| song.album_id.is_some());
    [
        found.artists.first().map(|artist| (FoundKind::Artists, &artist.name)),
        found.albums.first().map(|album| (FoundKind::Albums, &album.name)),
        song.map(|song| (FoundKind::Songs, &song.title)),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|(_, name)| fit(&plain(name), &text))
    .map(|(kind, _)| kind)
}

/// 0 is the best.
fn fit(name: &str, text: &str) -> u8 {
    let begins_a_word = |(at, _): (usize, &str)| name[..at].ends_with(' ');
    match () {
        () if name == text => 0,
        () if name.starts_with(text) => 1,
        () if name.match_indices(text).any(begins_a_word) => 2,
        () => 3,
    }
}

/// Letters that are no letter with an accent. Segno spells them out like this when it searches.
const SPELLED_OUT: [(char, &str); 11] = [
    ('ø', "o"),
    ('æ', "ae"),
    ('œ', "oe"),
    ('ß', "ss"),
    ('đ', "d"),
    ('ð', "d"),
    ('þ', "th"),
    ('ł', "l"),
    ('ı', "i"),
    ('ħ', "h"),
    ('ŋ', "n"),
];

/// What Segno looks at too: small letters without their accents, and digits. An apostrophe is nothing, and any other
/// sign stands between two words.
fn plain(text: &str) -> String {
    let apart = DecomposingNormalizer::new_nfd().normalize(text);
    let bare: String = apart
        .chars()
        .filter(|letter| !matches!(letter, '\u{300}'..='\u{36f}' | '\'' | '’'))
        .flat_map(char::to_lowercase)
        .collect();
    let mut plain = String::with_capacity(bare.len());
    // Together again: か and が are two letters.
    for letter in ComposingNormalizer::new_nfc().normalize(&bare).chars() {
        match SPELLED_OUT.iter().find(|(spelled, _)| *spelled == letter) {
            Some((_, letters)) => plain.push_str(letters),
            None if letter.is_alphanumeric() => plain.push(letter),
            None => plain.push(' '),
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;

    fn found(artist: Option<&str>, album: Option<&str>, song: Option<&str>) -> Found {
        fn first<T: serde::de::DeserializeOwned>(json: Option<serde_json::Value>) -> Vec<Arc<T>> {
            json.into_iter().map(|json| Arc::new(serde_json::from_value(json).unwrap())).collect()
        }
        Found {
            artists: first(artist.map(|name| json!({ "id": "ar", "name": name }))),
            albums: first(album.map(|name| json!({ "id": "al", "name": name }))),
            songs: first(song.map(|title| json!({ "id": "so", "title": title, "albumId": "al" }))),
            ..Found::default()
        }
    }

    #[test]
    fn the_name_that_fits_best() {
        let metal = found(Some("Babymetal"), Some("Metal Galaxy"), Some("Heavy Metal"));
        assert_eq!(best("metal", &metal), Some(FoundKind::Albums));
        assert_eq!(best("babymetal ", &metal), Some(FoundKind::Artists));
        assert_eq!(best("heavy  METAL", &metal), Some(FoundKind::Songs));
        // Equal goes before begins with, and a word that begins with it before any other.
        let dream = found(Some("Dream Theater"), Some("Daydream"), Some("Dream"));
        assert_eq!(best("dream", &dream), Some(FoundKind::Songs));
        let night = found(Some("Midnight"), Some("Live (Night Two)"), None);
        assert_eq!(best("night", &night), Some(FoundKind::Albums));
        assert_eq!(best("night two", &night), Some(FoundKind::Albums));
        let apostrophe = found(Some("Kasts"), Some("Men's Songs"), None);
        assert_eq!(best("s", &found(Some("Kasts"), Some("Men's Wear"), None)), Some(FoundKind::Artists));
        assert_eq!(best("s", &apostrophe), Some(FoundKind::Albums));
    }

    #[test]
    fn case_and_accents_do_not_count() {
        for (text, name) in [("bela", "Béla"), ("BÉLA", "bela"), ("be\u{301}la", "Béla")] {
            let found = found(Some("Isabela"), Some(name), None);
            assert_eq!(best(text, &found), Some(FoundKind::Albums), "{text}");
        }
    }

    #[test]
    fn signs_do_not_count() {
        let names = [
            ("don't stop", "Don’t Stop"),
            ("dont stop", "Don't Stop"),
            ("ac dc", "AC/DC"),
            ("jay-z", "JAY‐Z"),
            ("!!!", "!!!"),
        ];
        for (text, name) in names {
            // Equal, so it goes before one that begins with it.
            let longer = format!("{name} 2");
            assert_eq!(
                best(text, &found(Some(&longer), Some(name), None)),
                Some(FoundKind::Albums),
                "{text}"
            );
        }
    }

    #[test]
    fn letters_are_spelled_out_as_segno_does() {
        for (text, name) in [("mo", "MØ"), ("aegir", "Ægir"), ("strasse", "STRAẞE"), ("lodz", "Łódź")]
        {
            let longer = format!("{name} 2");
            assert_eq!(
                best(text, &found(Some(&longer), Some(name), None)),
                Some(FoundKind::Albums),
                "{text}"
            );
        }
        assert_eq!(best("が", &found(Some("か"), Some("が"), None)), Some(FoundKind::Albums));
    }

    #[test]
    fn at_a_tie_artist_album_song() {
        let same = Some("Epica");
        assert_eq!(best("epica", &found(same, same, same)), Some(FoundKind::Artists));
        assert_eq!(best("epica", &found(None, same, same)), Some(FoundKind::Albums));
    }

    #[test]
    fn only_what_can_be_opened() {
        let mut songs = found(None, None, Some("Epica"));
        assert_eq!(best("other", &songs), Some(FoundKind::Songs));
        songs.songs =
            vec![Arc::new(serde_json::from_value(json!({ "id": "so", "title": "Epica" })).unwrap())];
        assert_eq!(best("epica", &songs), None);
        assert_eq!(best("epica", &Found::default()), None);
    }
}
