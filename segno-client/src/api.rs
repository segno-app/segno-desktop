//! The objects of Segno's Connect v2 contract that the core reads, as Segno sends them. Unknown members are ignored
//! and an unknown enum value has a harmless reading (§2.6).
//!
//! With the feature `serialize`, what an app gets to see can be written again, under the same names.

use std::collections::HashMap;

use segno_core::api::{self as core_api, PlaybackRef, QueueEntry};
use serde::{Deserialize, Deserializer, de::Error as _};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
pub enum QueueState {
    Playing,
    Stopped,
    /// Also any value this version does not know (§2.6).
    #[default]
    #[serde(other)]
    Paused,
}

impl From<core_api::QueueState> for QueueState {
    fn from(state: core_api::QueueState) -> Self {
        match state {
            core_api::QueueState::Playing => Self::Playing,
            core_api::QueueState::Paused => Self::Paused,
            core_api::QueueState::Stopped => Self::Stopped,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    All,
    One,
    #[default]
    #[serde(other)]
    Off,
}

impl From<core_api::RepeatMode> for Repeat {
    fn from(mode: core_api::RepeatMode) -> Self {
        match mode {
            core_api::RepeatMode::Off => Self::Off,
            core_api::RepeatMode::All => Self::All,
            core_api::RepeatMode::One => Self::One,
        }
    }
}

impl From<Repeat> for core_api::RepeatMode {
    fn from(mode: Repeat) -> Self {
        match mode {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

/// What a device is, for its icon (§7.9.17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Phone,
    Tablet,
    Laptop,
    Desktop,
    Car,
    Web,
    #[default]
    #[serde(other)]
    Other,
}

impl Kind {
    pub(crate) fn from_wire(raw: &str) -> Self {
        match raw {
            "phone" => Self::Phone,
            "tablet" => Self::Tablet,
            "laptop" => Self::Laptop,
            "desktop" => Self::Desktop,
            "car" => Self::Car,
            "web" => Self::Web,
            _ => Self::Other,
        }
    }
}

/// The active player in Connect v2.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct ActivePlayer {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    pub expires_at: Time,
}

/// §7.9.3 (Connect v2 live view, enriched with cached queue entries for UI rendering).
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[cfg_attr(feature = "serialize", serde(rename_all = "camelCase"))]
pub struct LiveView {
    pub queue: Option<Queue>,
    pub active_player: Option<ActivePlayer>,
    pub devices: Vec<Device>,
    pub play_target: Option<PlayTarget>,
    pub last_player: Option<LastPlayer>,
    pub end_of_queue: Option<EndOfQueue>,
    pub now_playing_album_id: Option<String>,
}

impl<'de> Deserialize<'de> for LiveView {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = core_api::Live::deserialize(deserializer)?;
        Ok(Self::from_core(&wire, None))
    }
}

impl LiveView {
    /// Converts a `segno-core` Connect v2 `Live` snapshot into the desktop UI `LiveView`.
    /// When `items_omitted` is set on the wire queue, `cached_entries` supplies the known queue entries.
    pub(crate) fn from_core(live: &core_api::Live, cached_entries: Option<&[QueueEntry]>) -> Self {
        let active_player = live.active_player.as_ref().map(|ap| ActivePlayer {
            device_id: ap.device_id.clone(),
            device_name: ap.device_name.clone(),
            expires_at: Time(ap.expires_at.as_ms()),
        });
        let queue = live.queue.as_ref().map(|q| Queue::from_core(q, cached_entries));
        let devices = live
            .devices
            .iter()
            .map(|d| Device {
                device_id: d.device_id.clone(),
                device_name: d.device_name.clone(),
                app_name: d.app_name.clone(),
                kind: Kind::from_wire(&d.kind),
                online: d.online,
                is_holder: d.is_holder
                    || active_player.as_ref().is_some_and(|ap| ap.device_id == d.device_id),
                can_play: d.can_play,
            })
            .collect();
        let play_target = live
            .play_target
            .as_ref()
            .map(|t| PlayTarget { device_id: t.device_id.clone(), device_name: t.device_name.clone() });
        let end_of_queue = live
            .end_of_queue
            .as_ref()
            .map(|e| EndOfQueue { station_id: e.station_id.clone(), name: e.name.clone() });
        Self {
            queue,
            active_player,
            devices,
            play_target,
            last_player: None,
            end_of_queue,
            now_playing_album_id: live.now_playing_album_id.clone(),
        }
    }

    pub fn holder_id(&self) -> Option<&str> {
        self.active_player.as_ref().map(|ap| ap.device_id.as_str())
    }

    pub fn players(&self, own_device: &str) -> Vec<&Device> {
        players(&self.devices, own_device, |device| (&device.device_id, device.online && device.can_play))
    }
}

/// The choices of Play On (REQ-CON-08): this computer, then the other players that are online, in Segno's order.
/// `facts` are a device's id and whether it could play now.
pub fn players<D>(
    devices: impl IntoIterator<Item = D>,
    own_device: &str,
    facts: fn(&D) -> (&str, bool),
) -> Vec<D> {
    let is_own = |device: &D| facts(device).0 == own_device;
    let (mut players, others): (Vec<D>, Vec<D>) = devices.into_iter().partition(is_own);
    players.extend(others.into_iter().filter(|device| facts(device).1));
    players
}

/// §7.1 (Connect v2 queue). `entries` is authoritative; `items`, `album_ids`, `current_index`, and `position_ms`
/// are derived from `entries` and `playback` for UI ergonomics.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[cfg_attr(feature = "serialize", serde(rename_all = "camelCase"))]
pub struct Queue {
    pub id: String,
    pub name: String,
    pub items_version: u64,
    pub entries: Vec<QueueEntry>,
    pub items: Vec<String>,
    /// Parallel to `items`; `None` for a missing song.
    pub album_ids: Vec<Option<String>>,
    pub playback: Option<PlaybackRef>,
    pub current_index: usize,
    pub position_ms: u64,
    /// The position when Segno wrote this object.
    pub position_ms_at: u64,
    pub state: QueueState,
    pub finished: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub station: Option<String>,
    pub playlist_id: Option<String>,
    pub now: Option<Now>,
    pub version: u64,
    pub played_at: Option<Time>,
    pub played_by: Option<PlayedBy>,
}

impl Queue {
    pub(crate) fn from_core(q: &core_api::Queue, cached_entries: Option<&[QueueEntry]>) -> Self {
        let entries: Vec<QueueEntry> = if let Some(es) = &q.entries {
            es.clone()
        } else if let Some(es) = cached_entries {
            es.to_vec()
        } else {
            Vec::new()
        };
        let items = entries.iter().map(|e| e.song_id.clone()).collect();
        let album_ids = entries.iter().map(|e| e.album_id.clone()).collect();
        let current_index = q.playback.as_ref().map_or(0, |p| p.index);
        let position_ms = q.playback.as_ref().map_or(0, |p| p.position_ms);
        let now = q.now.as_ref().map(|n| Now {
            song_id: n.song_id.clone(),
            title: n.title.clone(),
            artist_name: n.artist_name.clone(),
            artist_id: n.artist_id.clone(),
            year: n.year,
            album_id: (!n.album_id.is_empty()).then(|| n.album_id.clone()),
            album_name: n.album_name.clone(),
            cover: n.cover.as_ref().map(|c| Cover { id: c.id.clone(), generated: c.generated }),
            duration_ms: n.duration_ms,
            album_rating: n.album_rating,
        });
        Self {
            id: q.id.clone(),
            name: q.name.clone(),
            items_version: q.items_version,
            entries,
            items,
            album_ids,
            playback: q.playback.clone(),
            current_index,
            position_ms,
            position_ms_at: q.position_ms_at,
            state: q.state.into(),
            finished: q.finished,
            shuffle: q.shuffle,
            repeat: q.repeat.into(),
            station: q.station.clone(),
            playlist_id: q.playlist_id.clone(),
            now,
            version: q.version,
            played_at: q.played_at.map(|t| Time(t.as_ms())),
            played_by: q.played_by.as_ref().map(|p| PlayedBy { device_id: p.device_id.clone() }),
        }
    }
}

impl<'de> Deserialize<'de> for Queue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = core_api::Queue::deserialize(deserializer)?;
        Ok(Self::from_core(&wire, None))
    }
}

/// The current song's display block.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Now {
    pub song_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist_name: String,
    pub artist_id: Option<String>,
    pub year: Option<i32>,
    pub album_id: Option<String>,
    #[serde(default)]
    pub album_name: String,
    pub cover: Option<Cover>,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub album_rating: u8,
}

/// A picture at Segno. The same picture always has the same id (§6.5).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Cover {
    pub id: String,
    /// A playlist's picture that Segno drew, with a transparent ground.
    #[serde(default)]
    pub generated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct PlayedBy {
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub is_holder: bool,
    #[serde(default)]
    pub can_play: bool,
}

/// Where Play goes now. Without a device it is whoever presses Play.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct PlayTarget {
    pub device_id: Option<String>,
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
pub enum LastPlayerState {
    Playing,
    Dropped,
    #[serde(other)]
    Paused,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct LastPlayer {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub kind: Kind,
    pub online: bool,
    pub state: LastPlayerState,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct EndOfQueue {
    pub station_id: String,
    #[serde(default)]
    pub name: String,
}

/// A moment on Segno's clock, in milliseconds since 1970. Compared only with other moments of Segno's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time(pub u64);

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let time = jiff::Timestamp::deserialize(deserializer)?;
        u64::try_from(time.as_millisecond()).map(Self).map_err(D::Error::custom)
    }
}

#[cfg(feature = "serialize")]
impl serde::Serialize for Time {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let time = i64::try_from(self.0).ok().and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok());
        time.ok_or_else(|| serde::ser::Error::custom("not a time"))?.serialize(serializer)
    }
}

/// `GET /queues/{id}?include=songs` (§7.2). A missing song is not in `songs`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct QueueWithSongs {
    #[serde(flatten)]
    pub queue: Queue,
    #[serde(default)]
    pub songs: HashMap<String, Song>,
}

/// `GET /songs?ids=` (§5.2). A missing song is not in it.
#[derive(Debug, Deserialize)]
pub struct Songs {
    pub items: Vec<Song>,
}

/// §4.5.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub album_id: Option<String>,
    #[serde(default)]
    pub album_name: String,
    #[serde(default)]
    pub artist_name: String,
    #[serde(default)]
    pub album_artist_name: String,
    #[serde(default)]
    pub credit: Vec<Credit>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub disc_subtitle: Option<String>,
    pub year: Option<i32>,
    #[serde(default)]
    pub duration_ms: u64,
    pub cover: Option<Cover>,
    #[serde(default)]
    pub replay_gain: ReplayGain,
    #[serde(default)]
    pub file: File,
}

/// The original.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct File {
    pub suffix: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase", default)]
pub struct ReplayGain {
    pub track_gain_db: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_gain_db: Option<f64>,
    pub album_peak: Option<f64>,
}

/// The device a command comes from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sender {
    pub device_id: String,
    pub device_name: String,
}

/// A piece of an artist credit. With an id it is a link.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    pub text: String,
    pub artist_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Date {
    pub year: i32,
    pub month: Option<u8>,
    pub day: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Disc {
    pub disc: u32,
    pub title: Option<String>,
    #[serde(default)]
    pub duration_ms: u64,
}

/// How far an album was heard since it was last started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub enum Progress {
    Playing,
    Unfinished,
    Finished,
    #[serde(other)]
    Other,
}

/// A device that wrote something, as it was called then.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Writer {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    /// `None`: Segno does not know the device any more.
    pub kind: Option<Kind>,
}

/// Where the user left an album (§8).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct ResumePoint {
    pub target_id: String,
    pub song_id: String,
    pub index: usize,
    pub position_ms: u64,
    #[serde(default)]
    pub song_duration_ms: u64,
    pub updated_at: Option<Time>,
    pub updated_by: Option<Writer>,
}

/// Which edition of an album this is.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Edition {
    pub title: Option<String>,
    pub year: Option<i32>,
}

/// An artist an album belongs to. The name is not always spelled as in the credit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct AlbumArtist {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// §4.5. In lists only what `Album::FIELDS` names is filled in.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub letter: String,
    #[serde(default)]
    pub artist_name: String,
    #[serde(default)]
    pub credit: Vec<Credit>,
    #[serde(default)]
    pub artists: Vec<AlbumArtist>,
    /// By Various Artists, so its songs say who performs them.
    #[serde(default)]
    pub is_compilation: bool,
    pub year: Option<i32>,
    pub release_date: Option<Date>,
    pub original_release_date: Option<Date>,
    #[serde(default)]
    pub release_types: Vec<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    pub record_label: Option<String>,
    pub catalog_number: Option<String>,
    pub edition: Option<Edition>,
    pub media: Option<String>,
    pub audio_format: Option<String>,
    #[serde(default)]
    pub song_count: usize,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub discs: Vec<Disc>,
    pub cover: Option<Cover>,
    pub accent: Option<Palette>,
    #[serde(default)]
    pub window_colors: Option<WindowColors>,
    pub created_at: Option<Time>,
    #[serde(default)]
    pub user_rating: u8,
    #[serde(default)]
    pub play_count: u32,
    pub last_listened_at: Option<Time>,
    /// When it was last started as an album.
    pub last_started_at: Option<Time>,
    pub progress: Option<Progress>,
    pub resume: Option<ResumePoint>,
    /// On an artist's page: the artist is only on some of its songs.
    #[serde(default)]
    pub appears_on: bool,
}

impl Album {
    /// The year every app shows for it: that of its first release.
    pub fn first_year(&self) -> Option<i32> {
        self.original_release_date.map(|date| date.year).or(self.year)
    }

    /// What lists ask for: a third of the whole.
    pub(crate) const FIELDS: &str = "id,name,letter,artistName,credit,artists,isCompilation,year,releaseDate,originalReleaseDate,songCount,durationMs,cover,accent,windowColors,createdAt,lastStartedAt,userRating,progress,resume";
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Without the article: "Beatles". `letter` and the order of the lists follow it.
    #[serde(default)]
    pub sort_name: String,
    #[serde(default)]
    pub letter: String,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub album_count: usize,
    /// With one album only, Play Newest and Play Best say nothing (§7.9.15).
    #[serde(default)]
    pub release_count: usize,
    #[serde(default)]
    pub song_count: usize,
    pub cover: Option<Cover>,
    pub accent: Option<Palette>,
    #[serde(default)]
    pub window_colors: Option<WindowColors>,
    pub mean_rating: Option<f64>,
    #[serde(default)]
    pub play_count: u32,
    /// Any song of it, also alone.
    pub last_played_at: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Owner {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub song_count: usize,
    #[serde(default)]
    pub duration_ms: u64,
    pub cover: Option<Cover>,
    pub accent: Option<Palette>,
    #[serde(default)]
    pub window_colors: Option<WindowColors>,
    pub owner: Option<Owner>,
    /// Somebody else's: it can't be changed or deleted (§5.3).
    #[serde(default)]
    pub read_only: bool,
    /// Monotonic playlist revision.
    #[serde(default)]
    pub version: u64,
    pub updated_at: Option<Time>,
    /// Without a cover: those of its first albums, 4 at most (§7.9.15). `null` beside a cover.
    pub mosaic: Option<Vec<Cover>>,
}

/// A colour in sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let digits = text
            .strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let number = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
        let [_, r, g, b] = number.ok_or_else(|| D::Error::custom("not a colour"))?.to_be_bytes();
        Ok(Self(r, g, b))
    }
}

#[cfg(feature = "serialize")]
impl serde::Serialize for Rgb {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Self(r, g, b) = self;
        serializer.collect_str(&format_args!("#{r:02x}{g:02x}{b:02x}"))
    }
}

/// The colours of a cover, as Segno worked them out (§6.7).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    /// For fills.
    pub raw: Rgb,
    pub text: Rgb,
    /// For what stands on a fill.
    pub on_accent: Rgb,
    pub backdrop: Glow,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Glow {
    pub color: Rgb,
    /// Multiplies the app's own opacities.
    pub strength: f64,
}

/// Whether a cover's ground counts as dark or light (§6.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "lowercase")]
pub enum WindowScheme {
    Light,
    /// Also any value this version does not know (§2.6).
    #[default]
    #[serde(other)]
    Dark,
}

/// The colours of a whole window from a cover, as Segno worked them out (§6.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct WindowColors {
    pub scheme: WindowScheme,
    pub ground: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
}

#[cfg(all(test, feature = "serialize"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::{Serialize, de::DeserializeOwned};
    use serde_json::{Value, json};

    /// Written again, it is what Segno sent.
    fn same<T: DeserializeOwned + Serialize>(sent: &Value) {
        let read: T = serde_json::from_value(sent.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), *sent);
    }

    fn palette() -> Value {
        json!({ "raw": "#0a1b2c", "text": "#ffffff", "onAccent": "#000000",
            "backdrop": { "color": "#102030", "strength": 0.5 } })
    }

    fn window_colors() -> Value {
        json!({ "scheme": "light", "ground": "#f3e600", "ink": "#191800", "accent": "#d51675" })
    }

    #[test]
    fn songs_and_albums_are_written_as_they_were_read() {
        let time = "2026-12-22T04:00:00Z";
        let cover = json!({ "id": "c", "generated": true });
        same::<Song>(&json!({ "id": "a", "title": "A", "albumId": "x", "albumName": "X", "artistName": "B",
            "albumArtistName": "B", "credit": [{ "text": "B", "artistId": "ar" }], "track": 1, "disc": 2,
            "discSubtitle": null, "year": 1998, "durationMs": 200_000, "cover": cover,
            "replayGain": { "trackGainDb": -6.5, "trackPeak": 1.0, "albumGainDb": null, "albumPeak": null },
            "file": { "suffix": "flac" } }));
        same::<Album>(&json!({ "id": "x", "name": "X", "letter": "X", "artistName": "B", "credit": [],
            "artists": [{ "id": "ar", "name": "B" }], "isCompilation": false, "year": 1998,
            "releaseDate": { "year": 1998, "month": 5, "day": null }, "originalReleaseDate": null,
            "releaseTypes": ["ep"], "genres": ["Trip-Hop"], "recordLabel": null, "catalogNumber": null,
            "edition": { "title": "Deluxe", "year": null }, "media": null, "audioFormat": "flac", "songCount": 1,
            "durationMs": 1, "discs": [{ "disc": 1, "title": null, "durationMs": 1 }], "cover": cover,
            "accent": palette(), "windowColors": window_colors(), "createdAt": time, "userRating": 5, "playCount": 3, "lastListenedAt": null,
            "lastStartedAt": time, "progress": "unfinished",
            "resume": { "targetId": "x", "songId": "a", "index": 0, "positionMs": 1, "songDurationMs": 2,
                "updatedAt": time, "updatedBy": { "deviceId": "d", "deviceName": "Pixel", "kind": null } },
            "appearsOn": false }));
        same::<Artist>(
            &json!({ "id": "ar", "name": "The B", "sortName": "B", "letter": "B", "genres": [], "albumCount": 1,
            "releaseCount": 1, "songCount": 1, "cover": null, "accent": null, "windowColors": null, "meanRating": 4.5, "playCount": 3,
            "lastPlayedAt": time }),
        );
        same::<Playlist>(
            &json!({ "id": "p", "name": "P", "comment": null, "songCount": 1, "durationMs": 1, "cover": null,
            "accent": null, "windowColors": null, "owner": { "id": "u", "name": "alice" }, "readOnly": true, "version": 2, "updatedAt": time,
            "mosaic": [cover] }),
        );
    }

    #[test]
    fn a_time_that_cannot_be_written_is_an_error() {
        assert!(serde_json::to_value(Time(u64::MAX)).is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod deserialize_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn window_colors_are_optional_and_ignore_unknown_members() {
        let older: Album = serde_json::from_value(json!({ "id": "x" })).unwrap();
        assert_eq!(older.window_colors, None);
        let full: WindowColors = serde_json::from_value(json!({
            "algorithm": "segno-window-colors", "version": 1, "coverId": "cv_1",
            "scheme": "future", "ground": "#16171A", "ink": "#F2F2F5", "accent": "#68BEC7"
        }))
        .unwrap();
        assert_eq!(
            full,
            WindowColors {
                scheme: WindowScheme::Dark,
                ground: Rgb(0x16, 0x17, 0x1A),
                ink: Rgb(0xF2, 0xF2, 0xF5),
                accent: Rgb(0x68, 0xBE, 0xC7),
            }
        );
    }

    #[test]
    fn queue_deserializes_from_connect_v2_entries_and_playback() {
        let q: Queue = serde_json::from_value(json!({
            "id": "q_1",
            "itemsVersion": 3,
            "entries": [
                { "entryId": "e1", "songId": "s1", "albumId": "al1" },
                { "entryId": "e2", "songId": "s2", "albumId": null }
            ],
            "playback": { "entryId": "e2", "songId": "s2", "index": 1, "positionMs": 4200, "playInstanceId": "pi1" },
            "positionMsAt": 4500,
            "state": "playing",
            "repeat": "all",
            "version": 9
        }))
        .unwrap();
        assert_eq!(q.items, ["s1", "s2"]);
        assert_eq!(q.album_ids, [Some("al1".into()), None]);
        assert_eq!(q.current_index, 1);
        assert_eq!(q.position_ms, 4200);
        assert_eq!(q.position_ms_at, 4500);
        assert_eq!(q.state, QueueState::Playing);
        assert_eq!(q.repeat, Repeat::All);
    }
}
