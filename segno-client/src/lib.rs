//! The core of the Segno desktop apps: Segno's API, the live queue and playback, without a user interface.
//! In all comments a bare "§" is a section of Segno's API, `api-v1.md`: `AGENTS.md` has the link.

pub mod api;
mod best;
pub mod blocks;
pub mod client;
pub mod clock;
pub mod colour;
mod commands;
mod covers;
pub mod device;
mod driver;
pub mod files;
pub mod http;
pub mod library;
pub mod machine;
mod media;
mod outbox;
pub mod player;
mod push;
mod queues;
mod ratings;
pub mod secret;
pub mod session;
mod songs;
mod waveforms;
