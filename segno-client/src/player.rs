//! What the core needs from a player of sound. A pause empties the player (`FadeOut` or `Stop`): it ends the lease (§7.9.4), and going on is a new load.

use std::{io, sync::Arc, time::Duration};

use crate::api::Sender;

/// How long the sound takes to go down on Pause and to come up on Resume (REQ-SND-08).
pub const FADE: Duration = Duration::from_millis(150);

/// One start of one song. The core makes a new one each time, so a late event cannot be taken for a newer one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StartId(pub u64);

/// Something that makes sound. It tells what happens through the function it was made with.
pub trait Player: Send {
    /// Never blocks.
    fn send(&self, command: Command);
}

#[derive(Clone)]
pub enum Command {
    /// Plays `current` from `at_ms` in place of everything before, and goes on with `next` without a gap.
    Load {
        current: Item,
        next: Option<Item>,
        at_ms: u64,
        /// It comes up from silence within `FADE`.
        fades_in: bool,
        why: Why,
    },
    /// Replaces the song after the current one. Answered with `Event::NextIs`.
    SetNext(Option<Item>),
    Seek {
        ms: u64,
    },
    /// Silent at once.
    Stop,
    /// Like `Stop`, but what sounds goes down to silence within `FADE`. The player counts as empty from now on.
    FadeOut,
    /// `level` from 0 to 1.
    Volume {
        level: f64,
        muted: bool,
    },
}

/// Why a song starts. A player that also plays other things decides by it whether it gives way (REQ-PLY-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// Somebody pressed it on this computer.
    Pressed,
    /// Another device chose this computer as the output.
    PlayOn { from: Option<Sender> },
    /// Another device started something that plays here. `None`: Segno did it by itself, such as the DJ.
    Asked { from: Option<Sender> },
    /// This computer is the player already: Next, a jump, a skipped song.
    GoesOn,
}

#[derive(Clone)]
pub struct Item {
    pub start: StartId,
    pub media: Arc<dyn Media>,
    /// Holds from the first sample to the last (REQ-SND-03).
    pub gain_db: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// It can be heard now.
    Sounding(StartId),
    /// Where it is, about once a second and after a seek.
    Place { start: StartId, ms: u64 },
    /// No more bytes have come, so it stands still until there are enough again. Told until it goes on.
    Waiting(StartId),
    /// What will follow the current song.
    NextIs(Option<StartId>),
    /// The current song was heard to its end, and now the prepared one is heard, or loads.
    Advanced { from: StartId, to: StartId },
    /// It ran to its end and nothing follows.
    Ended(StartId),
    /// It stopped at this place. The player is empty now.
    Failed { start: StartId, ms: u64, reason: Reason },
    /// It is busy with something else and does not give way. This comes in place of `Sounding`, and the player is empty now.
    Busy(StartId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The stream broke off and could not be taken up again.
    Broken,
    /// Not a sound file this player knows.
    Unplayable,
    /// The computer has no working sound output.
    NoOutput,
}

/// The bytes of one song. The core brings them, so that all rules of the network exist once (REQ-SEC-01).
pub trait Media: Send + Sync {
    /// Must not wait for the network: only the stream's own functions can be cancelled.
    fn open(&self) -> Box<dyn Stream>;

    /// Which song it is. Two media with the same one have the same bytes. `None` when nobody knows.
    fn song(&self) -> Option<&str> {
        None
    }

    /// What kind of file it is, as Segno names it: "flac", "mp3", "opus" (§4.5). `None` when Segno does not say.
    fn suffix(&self) -> Option<&str> {
        None
    }
}

/// Reads may block, and end with an error after a time limit or when cancelled.
pub trait Stream: Send {
    fn size(&mut self) -> Option<u64>;
    /// 0 is the end.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize>;
    fn seek(&mut self, to: u64) -> io::Result<()>;
    /// Ends a blocked read from any thread. Reads after it fail.
    fn canceller(&self) -> Arc<dyn Fn() + Send + Sync>;
}
