//! User press types, outcomes, and notices shared with desktop UIs and FFI bindings.

use super::edit::Edit;
use crate::{
    api::{Queue, Repeat},
    http::Code,
    player::Reason,
};

/// Names one press. The core counts from 1, so an app can use 0 for "none".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PressId(pub u64);

/// What became of a press (REQ-CON-14). Each gets exactly one. The words are in the notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The live view shows it by now.
    Done,
    /// Nobody waits for it any more. Segno may have carried it out all the same: the live view tells what is true.
    GivenUp,
    /// Not carried out, or not known to be. A notice says why.
    Failed,
}

/// Something the user does that Segno carries out or passes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    Play,
    /// Play on this computer, wherever the music was: what a headphone's button means.
    PlayHere,
    Pause,
    /// Pause what plays or starts on this computer, and nothing elsewhere: what lost headphones mean.
    PauseHere,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    /// `song_id` guards against a list that changed meanwhile.
    Jump {
        index: usize,
        song_id: String,
    },
    Load {
        what: Load,
        index: usize,
        position_ms: u64,
    },
    /// Clear: an empty queue becomes the live one.
    New,
    /// Another queue becomes the live one. Without `index` it goes on at its place. `here`: on this computer.
    Switch {
        queue_id: String,
        index: Option<usize>,
        here: bool,
    },
    SkipAlbum,
    /// Without an album it is the one that plays.
    Dislike {
        album_id: Option<String>,
    },
    Shuffle(bool),
    Repeat(Repeat),
    /// Play On.
    Transfer {
        device_id: String,
    },
    Edit(Edit),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    Album(String),
    Playlist(String),
    Station(String),
    Songs { ids: Vec<String>, name: Option<String> },
    Artist { id: String, order: ArtistOrder, shuffle: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistOrder {
    Discography,
    Newest,
    Best,
}

impl From<ArtistOrder> for segno_core::api::ArtistOrder {
    fn from(order: ArtistOrder) -> Self {
        match order {
            ArtistOrder::Discography => Self::Discography,
            ArtistOrder::Newest => Self::Newest,
            ArtistOrder::Best => Self::Best,
        }
    }
}

/// The songs of a queue, as they were at some moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueList {
    pub queue_id: String,
    pub items: Vec<String>,
}

impl QueueList {
    pub fn of(queue: &Queue) -> Self {
        Self { queue_id: queue.id.clone(), items: queue.items.clone() }
    }

    /// Without a queue, the first edit gets one made.
    pub fn is_of(&self, queue_id: &str) -> bool {
        self.queue_id == queue_id || self.queue_id.is_empty()
    }

    /// An edit made for this list, for the one there is now.
    pub(crate) fn again(&self, edit: &Edit, now: &Self) -> Option<Edit> {
        self.is_of(&now.queue_id).then(|| edit.again(&self.items, &now.items)).flatten()
    }
}

/// Why something was not added to the queue: its songs could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddFailure {
    NoAnswer,
    /// It is not in the library any more.
    Gone,
    /// Segno answered something else.
    Failed,
    /// There are no songs in it.
    Empty,
}

/// One line for the user. The app has the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The other device did not react.
    DidNotRespond {
        device: String,
    },
    /// The other device said that it cannot, with Segno's name for the reason.
    CouldNot {
        device: String,
        reason: String,
    },
    SegnoDidNotAnswer,
    Refused(Code),
    /// The queue changed meanwhile, so the edit or the picked song no longer fits.
    QueueChanged,
    /// This was not added to the queue. What was added after it is.
    NotAdded(AddFailure),
    /// Every song of it is gone from the library.
    NothingToPlay,
    /// No sound came in time.
    DidNotStart,
    PlaybackFailed(Reason),
    /// This song is damaged. The music goes on with the next one, or the queue is over.
    Skipped {
        title: String,
    },
    /// Segno took the dislike: this album never plays on the DJ again.
    Disliked {
        album_id: String,
    },
    /// Segno did not take the stars; the old ones are back.
    NotRated,
    /// A mistake in the app itself. Playing here has stopped.
    Internal,
}
