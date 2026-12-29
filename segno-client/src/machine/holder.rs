//! Local playback view for the UI (`Here`) when this computer is the active player.

use super::{list::Gain, live::Anchor};

/// What this computer plays. Segno's view follows a moment later.
#[derive(Debug, Clone, PartialEq)]
pub struct Here {
    /// Its row in the list that is shown with it. `None`: the song is not in that list, or another queue is shown.
    pub index: Option<usize>,
    pub song_id: String,
    pub place: Anchor,
    /// True while audio is actively playing on this computer.
    pub playing: bool,
    /// ReplayGain applied to the active track.
    pub gain: Option<Gain>,
}
