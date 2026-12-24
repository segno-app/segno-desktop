//! Album, artist, playlist and song: every one of them behaves the same wherever it is shown (REQ-BRW-07).

use std::sync::Arc;

use segno_client::api::{Album, Artist, Cover, Playlist, ResumePoint, Song};

use crate::{context::Goto, state::State, words};

/// How much of an unfinished album was heard, from 0 to 1.
fn heard(resume: &ResumePoint, songs: usize) -> f64 {
    let song = resume.position_ms as f64 / resume.song_duration_ms.max(1) as f64;
    (resume.index as f64 + song.min(1.0)) / songs.max(1) as f64
}

/// The same for the mark. A few minutes are not worth one.
pub fn worth_a_mark(album: &Album) -> Option<f64> {
    album
        .resume
        .as_ref()
        .map(|resume| heard(resume, album.song_count))
        .filter(|heard| (0.1..1.0).contains(heard))
}

/// What Play does with a thing (design guide, section 8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    Play,
    /// Its song is the current one, and plays: nothing.
    Plays,
    /// The same, paused.
    GoOn,
    /// An album that was left in this song, counted from 1, with so much of it heard.
    Resume {
        song: usize,
        heard: f64,
    },
}

impl Start {
    pub fn words(self) -> String {
        match self {
            Self::Play | Self::Plays => "Play".into(),
            Self::GoOn => "Resume".into(),
            Self::Resume { song, .. } => format!("Resume Song {song}"),
        }
    }

    /// For the ring round ▶.
    pub fn heard(self) -> Option<f64> {
        if let Self::Resume { heard, .. } = self { Some(heard) } else { None }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Thing {
    Album(Arc<Album>),
    Artist(Arc<Artist>),
    Playlist(Arc<Playlist>),
    Song(Arc<Song>),
}

impl Thing {
    pub fn id(&self) -> &str {
        match self {
            Self::Album(album) => &album.id,
            Self::Artist(artist) => &artist.id,
            Self::Playlist(playlist) => &playlist.id,
            Self::Song(song) => &song.id,
        }
    }

    pub fn is_same(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other) && self.id() == other.id()
    }

    pub fn title(&self) -> &str {
        match self {
            Self::Album(album) => &album.name,
            Self::Artist(artist) => &artist.name,
            Self::Playlist(playlist) => &playlist.name,
            Self::Song(song) => &song.title,
        }
    }

    pub fn subtitle(&self) -> String {
        match self {
            Self::Album(album) => album.artist_name.clone(),
            Self::Artist(artist) => artist.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "),
            Self::Playlist(playlist) if playlist.song_count == 0 => words::songs(0),
            Self::Playlist(playlist) => {
                format!("{} · {}", words::songs(playlist.song_count), words::length(playlist.duration_ms))
            }
            Self::Song(song) => format!("{} · {}", song.artist_name, song.album_name),
        }
    }

    pub fn cover(&self) -> Option<&Cover> {
        match self {
            Self::Album(album) => album.cover.as_ref(),
            Self::Artist(artist) => artist.cover.as_ref(),
            Self::Playlist(playlist) => playlist.cover.as_ref(),
            Self::Song(song) => song.cover.as_ref(),
        }
    }

    /// Stands for a missing cover.
    pub fn symbol(&self) -> &'static str {
        match self {
            Self::Artist(_) => "avatar-default-symbolic",
            Self::Playlist(_) => "segno-playlist-symbolic",
            _ => "segno-music-symbolic",
        }
    }

    /// Whether the song at the queue's place is, or belongs to, this one.
    pub fn is_now(&self, state: &State) -> bool {
        match self {
            Self::Album(album) => state.is_now_album(&album.id),
            Self::Artist(artist) => state.is_now_artist(&artist.id),
            Self::Playlist(playlist) => state.is_now_playlist(&playlist.id),
            Self::Song(song) => state.now().as_ref().is_some_and(|now| now.song_id == song.id),
        }
    }

    /// The same as `Context::play` does.
    pub fn start(&self, state: &State) -> Start {
        match self {
            Self::Album(_) | Self::Playlist(_) if self.is_now(state) => {
                if state.plays() {
                    Start::Plays
                } else {
                    Start::GoOn
                }
            }
            Self::Album(album) => album.resume.as_ref().map_or(Start::Play, |resume| Start::Resume {
                song: resume.index + 1,
                heard: heard(resume, album.song_count),
            }),
            _ => Start::Play,
        }
    }

    /// Its own page, or the page it is on.
    pub fn page(&self) -> Option<Goto> {
        match self {
            Self::Album(album) => Some(Goto::Album(album.id.clone())),
            Self::Artist(artist) => Some(Goto::Artist(artist.id.clone())),
            Self::Playlist(playlist) => Some(Goto::Playlist(playlist.id.clone())),
            Self::Song(song) => song.album_id.clone().map(Goto::Album),
        }
    }

    pub fn artist_page(&self) -> Option<Goto> {
        let (credit, artists) = match self {
            Self::Album(album) => (&album.credit, &*album.artists),
            Self::Song(song) => (&song.credit, &[][..]),
            _ => return None,
        };
        let credited = credit.iter().find_map(|credit| credit.artist_id.clone());
        credited.or_else(|| Some(artists.first()?.id.clone())).map(Goto::Artist)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-BRW-04.
    #[test]
    fn an_album_says_where_it_was_left() {
        let left = |index, position_ms, songs| {
            let resume = ResumePoint {
                target_id: String::new(),
                song_id: String::new(),
                index,
                position_ms,
                song_duration_ms: 1000,
                updated_at: None,
                updated_by: None,
            };
            heard(&resume, songs)
        };
        assert_eq!([left(0, 0, 10), left(5, 0, 10), left(9, 500, 10)], [0.0, 0.5, 0.95]);
        assert_eq!([left(0, 500, 1), left(0, 2000, 1), left(0, 0, 0)], [0.5, 1.0, 0.0]);
        let start = Start::Resume { song: 4, heard: 0.3 };
        assert_eq!((start.words().as_str(), start.heard()), ("Resume Song 4", Some(0.3)));
        assert_eq!((Start::GoOn.words().as_str(), Start::GoOn.heard()), ("Resume", None));
    }
}
