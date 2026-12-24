//! Whose colour the window has (REQ-COL-01, 05 to 07). Nothing else in the app decides this.

use std::collections::{HashMap, HashSet};

use crate::api::{Cover, Palette};

/// What the page in front has to say about the colour.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Showing {
    /// It has no colour of its own, so the playing album's applies.
    #[default]
    Playing,
    /// It will have its own, but does not know it yet.
    Loading,
    /// It is the page of this album, artist or playlist.
    Own { cover: Option<Cover>, palette: Option<Palette> },
}

/// The one colour of the window.
#[derive(Debug, Clone, PartialEq)]
pub struct Colour {
    pub palette: Palette,
    /// For the backdrop. Without one it is the palette alone.
    pub cover: Option<Cover>,
}

#[derive(Debug, Default)]
pub struct Colours {
    showing: Showing,
    /// The cover of the playing album. The outer one is empty until Segno has said what plays.
    playing: Option<Option<Cover>>,
    fallback: Option<Palette>,
    /// By cover. `None`: Segno has no colours for it.
    palettes: HashMap<String, Option<Palette>>,
    asked: HashSet<String>,
    shown: Option<Colour>,
}

/// What came of a change.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    pub show: Option<Colour>,
    /// The cover whose palette is to be read.
    pub ask: Option<String>,
}

impl Colours {
    pub fn showing(&mut self, showing: Showing) -> Step {
        if let Showing::Own { cover: Some(cover), palette: Some(palette) } = &showing {
            self.palettes.insert(cover.id.clone(), Some(*palette));
        }
        self.showing = showing;
        self.step()
    }

    pub fn playing(&mut self, cover: Option<Cover>) -> Step {
        self.playing = Some(cover);
        self.step()
    }

    pub fn fallback(&mut self, palette: Palette) -> Step {
        self.fallback = Some(palette);
        self.step()
    }

    /// `Ok(None)`: Segno has none. An error: it did not answer, and is asked again with the next change.
    pub fn answer(&mut self, cover_id: &str, palette: Result<Option<Palette>, ()>) -> Step {
        self.asked.remove(cover_id);
        let Ok(palette) = palette else { return Step::default() };
        self.palettes.insert(cover_id.into(), palette);
        self.step()
    }

    fn step(&mut self) -> Step {
        let cover = match (&self.showing, &self.playing) {
            (Showing::Own { cover, .. }, _) => cover,
            (Showing::Playing, Some(cover)) => cover,
            (Showing::Loading, _) | (Showing::Playing, None) => return Step::default(),
        };
        let palette = match cover {
            None => None,
            Some(cover) => match self.palettes.get(&cover.id) {
                Some(palette) => *palette,
                None => {
                    let ask = self.asked.insert(cover.id.clone()).then(|| cover.id.clone());
                    return Step { show: None, ask };
                }
            },
        };
        let Some(palette) = palette.or(self.fallback) else { return Step::default() };
        let colour = Colour { palette, cover: cover.clone() };
        if self.shown.as_ref() == Some(&colour) {
            return Step::default();
        }
        self.shown = Some(colour.clone());
        Step { show: Some(colour), ask: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Glow, Rgb};

    fn cover(id: &str) -> Option<Cover> {
        Some(Cover { id: id.into(), generated: false })
    }

    fn palette(value: u8) -> Palette {
        let rgb = Rgb(value, value, value);
        Palette { raw: rgb, text: rgb, on_accent: rgb, backdrop: Glow { color: rgb, strength: 1.0 } }
    }

    fn shows(id: Option<&str>, value: u8) -> Step {
        Step { show: Some(Colour { palette: palette(value), cover: id.and_then(cover) }), ask: None }
    }

    fn asks(id: &str) -> Step {
        Step { show: None, ask: Some(id.into()) }
    }

    fn own(id: &str, value: Option<u8>) -> Showing {
        Showing::Own { cover: cover(id), palette: value.map(palette) }
    }

    #[test]
    fn the_page_then_the_playing_album_then_segnos_own() {
        let mut colours = Colours::default();
        assert_eq!(colours.fallback(palette(1)), Step::default(), "it is not known yet what plays");
        assert_eq!(colours.playing(None), shows(None, 1));
        assert_eq!(colours.playing(cover("a")), asks("a"), "the old colour stays meanwhile");
        assert_eq!(colours.answer("a", Ok(Some(palette(2)))), shows(Some("a"), 2));
        assert_eq!(colours.showing(own("b", Some(3))), shows(Some("b"), 3));
        assert_eq!(colours.playing(cover("c")), Step::default(), "the page has its own");
        assert_eq!(colours.showing(Showing::Loading), Step::default());
        assert_eq!(colours.showing(Showing::Playing), asks("c"));
        assert_eq!(colours.answer("c", Ok(None)), shows(Some("c"), 1), "a cover without colours");
    }

    #[test]
    fn a_late_colour_is_dropped() {
        let mut colours = Colours::default();
        colours.playing(cover("a"));
        assert_eq!(colours.showing(own("b", None)), asks("b"));
        assert_eq!(colours.answer("a", Ok(Some(palette(1)))), Step::default());
        colours.showing(Showing::Loading);
        assert_eq!(colours.answer("b", Ok(Some(palette(2)))), Step::default());
        assert_eq!(colours.showing(Showing::Playing), shows(Some("a"), 1), "it is known by now");
    }

    #[test]
    fn the_same_again_changes_nothing() {
        let mut colours = Colours::default();
        colours.playing(cover("a"));
        assert_eq!(colours.playing(cover("a")), Step::default(), "asked once");
        assert_eq!(colours.answer("a", Err(())), Step::default());
        assert_eq!(colours.playing(cover("a")), asks("a"), "and once more after no answer");
        colours.answer("a", Ok(Some(palette(1))));
        assert_eq!(colours.playing(cover("a")), Step::default());
        assert_eq!(colours.showing(own("a", Some(1))), Step::default());
    }
}
