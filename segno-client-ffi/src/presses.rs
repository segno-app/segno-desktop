//! What the user does, and what the core says about it.

use segno_client::{
    http::Code,
    machine::{
        edit,
        lane::{self, Notice as Said},
    },
    player::Reason,
};

use crate::records::Repeat;

fn index(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn indices(values: Vec<u32>) -> Vec<usize> {
    values.into_iter().map(index).collect()
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum ArtistOrder {
    Discography,
    Newest,
    Best,
}

impl From<ArtistOrder> for lane::ArtistOrder {
    fn from(order: ArtistOrder) -> Self {
        match order {
            ArtistOrder::Discography => Self::Discography,
            ArtistOrder::Newest => Self::Newest,
            ArtistOrder::Best => Self::Best,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum Load {
    Album { id: String },
    Playlist { id: String },
    Station { id: String },
    Songs { ids: Vec<String>, name: Option<String> },
    Artist { id: String, order: ArtistOrder, shuffle: bool },
}

impl From<Load> for lane::Load {
    fn from(load: Load) -> Self {
        match load {
            Load::Album { id } => Self::Album(id),
            Load::Playlist { id } => Self::Playlist(id),
            Load::Station { id } => Self::Station(id),
            Load::Songs { ids, name } => Self::Songs { ids, name },
            Load::Artist { id, order, shuffle } => Self::Artist { id, order: order.into(), shuffle },
        }
    }
}

/// What goes into the queue.
///
/// Of an album, a disc or a playlist the core reads the songs first. All that is added goes to Segno in the order in which
/// it was pressed, so an app reads nothing itself and presses at once. When the songs cannot be read,
/// `Notice::NotAdded` comes, and what was added after them goes on. Nothing is added any more once the user has started
/// something else, a new queue or an earlier one.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Songs {
    Ids {
        ids: Vec<String>,
    },
    Artist {
        id: String,
        order: ArtistOrder,
        shuffle: bool,
    },
    Album {
        id: String,
    },
    /// `number` as the songs have it; those without one are on disc 1.
    Disc {
        album_id: String,
        number: u32,
    },
    Playlist {
        id: String,
    },
}

impl From<Songs> for edit::Songs {
    fn from(songs: Songs) -> Self {
        match songs {
            Songs::Ids { ids } => Self::Ids(ids),
            Songs::Artist { id, order, shuffle } => Self::Artist { id, order: order.into(), shuffle },
            Songs::Album { id } => Self::Album(id),
            Songs::Disc { album_id, number } => Self::Disc { album_id, number },
            Songs::Playlist { id } => Self::Playlist(id),
        }
    }
}

/// What became of a press. The words are in the notices.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Outcome {
    /// `Live` shows it by now.
    Done,
    /// Nobody waits for it any more. Segno may have carried it out all the same: `Live` tells what is true.
    GivenUp,
    /// Not carried out, or not known to be. A `Notice` says why.
    Failed,
}

impl From<lane::Outcome> for Outcome {
    fn from(outcome: lane::Outcome) -> Self {
        match outcome {
            lane::Outcome::Done => Self::Done,
            lane::Outcome::GivenUp => Self::GivenUp,
            lane::Outcome::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum Press {
    Play,
    /// Play on this computer, wherever the music was, and a finished queue from its start. It changes nothing while this
    /// computer plays.
    ///
    /// It is meant for the system's Play, as a headphone sends it, not for the app's own button. Where the system does not
    /// tell Play from Play/Pause, it is meant only for a finished queue, and `Play` for all else.
    PlayHere,
    Pause,
    /// Pause what plays or is about to start on this computer. Another device's music goes on, and a Play On from there to
    /// here is refused. It does nothing when no music is here or on its way here.
    ///
    /// It is meant for lost headphones, and for the system's Pause where that is for this computer only.
    PauseHere,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    Jump {
        index: u32,
        song_id: String,
    },
    Load {
        what: Load,
        index: u32,
        position_ms: u64,
    },
    New,
    Switch {
        queue_id: String,
    },
    SkipAlbum,
    Dislike {
        album_id: Option<String>,
    },
    Shuffle {
        on: bool,
    },
    Repeat {
        mode: Repeat,
    },
    Transfer {
        device_id: String,
    },
    Append {
        songs: Songs,
    },
    PlayNext {
        songs: Songs,
    },
    /// Into the gap before `at` of the list that the user saw. `before` and `after` are its neighbours.
    ///
    /// Its places, and those of `Remove` and `Move`, are the ones in the live queue of the last `Update::Live`, also when
    /// an edit before it has no answer yet. The core finds them again when that one is through. An edit that no longer
    /// fits is not made, and `Notice::QueueChanged` comes. Without `after` it is the end, which stays the end. Songs to be removed that are gone already are left out.
    Insert {
        songs: Songs,
        at: u32,
        before: Option<String>,
        after: Option<String>,
    },
    /// `song_ids` are the songs at `indices`. For the places see `Insert`.
    Remove {
        indices: Vec<u32>,
        song_ids: Vec<String>,
    },
    /// As one block, so that the first one ends up at index `to` of the list after the move. For the places see `Insert`.
    Move {
        indices: Vec<u32>,
        song_ids: Vec<String>,
        to: u32,
    },
}

impl From<Press> for lane::Press {
    fn from(press: Press) -> Self {
        match press {
            Press::Play => Self::Play,
            Press::PlayHere => Self::PlayHere,
            Press::Pause => Self::Pause,
            Press::PauseHere => Self::PauseHere,
            Press::Next => Self::Next,
            Press::Previous => Self::Previous,
            Press::Seek { position_ms } => Self::Seek { position_ms },
            Press::Jump { index: at, song_id } => Self::Jump { index: index(at), song_id },
            Press::Load { what, index: at, position_ms } => {
                Self::Load { what: what.into(), index: index(at), position_ms }
            }
            Press::New => Self::New,
            Press::Switch { queue_id } => Self::Switch { queue_id, index: None, here: false },
            Press::SkipAlbum => Self::SkipAlbum,
            Press::Dislike { album_id } => Self::Dislike { album_id },
            Press::Shuffle { on } => Self::Shuffle(on),
            Press::Repeat { mode } => Self::Repeat(mode.into()),
            Press::Transfer { device_id } => Self::Transfer { device_id },
            Press::Append { songs } => Self::Edit(edit::Edit::Append(songs.into())),
            Press::PlayNext { songs } => Self::Edit(edit::Edit::PlayNext(songs.into())),
            Press::Insert { songs, at, before, after } => Self::Edit(edit::Edit::Insert {
                songs: songs.into(),
                place: edit::Place { at: index(at), before, after },
            }),
            Press::Remove { indices: at, song_ids } => {
                Self::Edit(edit::Edit::Remove { indices: indices(at), song_ids })
            }
            Press::Move { indices: at, song_ids, to } => {
                Self::Edit(edit::Edit::Move { indices: indices(at), song_ids, to: index(to) })
            }
        }
    }
}

/// Why Segno refused a press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Refusal {
    EmptyQueue,
    EndOfQueue,
    NothingToPlay,
    NoPlayer,
    DeviceOffline,
    SingleRelease,
    NotFound,
    QueueChanged,
    NotReady,
    Other,
}

impl From<Code> for Refusal {
    fn from(code: Code) -> Self {
        match code {
            Code::EmptyQueue => Self::EmptyQueue,
            Code::EndOfQueue => Self::EndOfQueue,
            Code::NothingToPlay => Self::NothingToPlay,
            Code::NoPlayer => Self::NoPlayer,
            Code::DeviceOffline => Self::DeviceOffline,
            Code::SingleRelease => Self::SingleRelease,
            Code::NotFound => Self::NotFound,
            Code::IndexMismatch | Code::VersionConflict | Code::UnknownItems => Self::QueueChanged,
            Code::Unavailable => Self::NotReady,
            _ => Self::Other,
        }
    }
}

/// Why something was not added to the queue: its songs could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AddFailure {
    NoAnswer,
    /// It is not in the library any more.
    Gone,
    /// Segno answered something else.
    Failed,
    /// There are no songs in it.
    Empty,
}

impl From<lane::AddFailure> for AddFailure {
    fn from(why: lane::AddFailure) -> Self {
        match why {
            lane::AddFailure::NoAnswer => Self::NoAnswer,
            lane::AddFailure::Gone => Self::Gone,
            lane::AddFailure::Failed => Self::Failed,
            lane::AddFailure::Empty => Self::Empty,
        }
    }
}

/// One line for the user. The app has the words.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Notice {
    DidNotRespond {
        device: String,
    },
    /// `reason` is Segno's name for it.
    CouldNot {
        device: String,
        reason: String,
    },
    SegnoDidNotAnswer,
    Refused {
        why: Refusal,
    },
    QueueChanged,
    /// The album, disc or playlist that was added first of those that still waited. It is no answer to a press of the
    /// player.
    NotAdded {
        why: AddFailure,
    },
    NothingToPlay,
    DidNotStart,
    /// The connection broke off, so the music is paused.
    BrokeOff,
    Unplayable,
    /// This song is damaged, and the music goes on with the next one.
    Skipped {
        title: String,
    },
    NoOutput,
    /// Segno took the dislike: this album never plays on the DJ again.
    Disliked {
        album_id: String,
    },
    NotRated,
    Internal,
}

impl From<Said> for Notice {
    fn from(notice: Said) -> Self {
        match notice {
            Said::DidNotRespond { device } => Self::DidNotRespond { device },
            Said::CouldNot { device, reason } => Self::CouldNot { device, reason },
            Said::SegnoDidNotAnswer => Self::SegnoDidNotAnswer,
            Said::Refused(code) => Self::Refused { why: code.into() },
            Said::QueueChanged => Self::QueueChanged,
            Said::NotAdded(why) => Self::NotAdded { why: why.into() },
            Said::NothingToPlay => Self::NothingToPlay,
            Said::DidNotStart => Self::DidNotStart,
            Said::PlaybackFailed(Reason::Broken) => Self::BrokeOff,
            Said::PlaybackFailed(Reason::Unplayable) => Self::Unplayable,
            Said::PlaybackFailed(Reason::NoOutput) => Self::NoOutput,
            Said::Skipped { title } => Self::Skipped { title },
            Said::Disliked { album_id } => Self::Disliked { album_id },
            Said::NotRated => Self::NotRated,
            Said::Internal => Self::Internal,
        }
    }
}
