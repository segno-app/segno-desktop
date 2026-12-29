//! Minimal Connect v2 facade types shared with desktop UIs and FFI bindings.
//! All Connect v2 state machine logic lives in `segno_core::machine::Machine`.

pub(crate) mod adding;
pub mod edit;
pub mod holder;
pub mod lane;
pub mod link;
pub mod list;
pub mod live;

pub use adding::ReadId;
#[cfg(test)]
pub use list::tests::answer as list_answer;

use crate::api::{LastPlayer, ResumePoint};

/// Steady milliseconds: they never jump and also count while the computer sleeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Steady(pub u64);

impl Steady {
    pub fn since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }

    pub(crate) fn to_core(self) -> segno_core::clock::Steady {
        segno_core::clock::Steady(self.0)
    }

    pub(crate) fn from_core(steady: segno_core::clock::Steady) -> Self {
        Self(steady.0)
    }
}

/// Library/metadata push events that `Library`, `Waveforms`, `Queues`, and `Ratings` react to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Library { generation: Option<String> },
    Waveforms(Vec<String>),
    Queues,
    All,
    Resume { album_id: String, point: Option<Box<ResumePoint>> },
    Rated { album_id: String, rating: u8 },
}

/// What the player's buttons and lines go by, the same in every app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// At the end of the queue Segno would refuse Next.
    pub can_go_next: bool,
    /// Previous and the seek bar. A queue that ran to its end has neither.
    pub can_go_back: bool,
    /// The device that the music is on its way to, from the press until Segno says how it went.
    pub moving_to: Option<String>,
    /// Always `None` in Connect v2 (retained for desktop UI/FFI compatibility).
    pub lost: Option<LastPlayer>,
}
