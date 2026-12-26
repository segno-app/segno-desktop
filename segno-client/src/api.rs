//! The objects of Segno's contract that the core reads, as Segno sends them. Unknown members are ignored and an
//! unknown enum value has a harmless reading (§2.6).
//!
//! With the feature `serialize`, what an app gets to see can be written again, under the same names. It is no copy of
//! Segno's answer: what the core does not read is missing, and an unknown value has become its harmless reading.

use std::collections::HashMap;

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

/// §7.9.3.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct LiveView {
    pub queue: Option<Queue>,
    #[serde(default)]
    pub devices: Vec<Device>,
    pub play_target: Option<PlayTarget>,
    pub last_player: Option<LastPlayer>,
    pub end_of_queue: Option<EndOfQueue>,
    pub now_playing_album_id: Option<String>,
}

impl LiveView {
    /// The other device that Segno lost while it played (REQ-CON-09). It counts until somebody plays again.
    pub fn lost(&self, own_device: &str) -> Option<&LastPlayer> {
        let last = self.last_player.as_ref()?;
        let is_stopped = self.queue.as_ref().is_some_and(|queue| queue.state != QueueState::Playing);
        (is_stopped && last.state == LastPlayerState::Dropped && last.device_id != own_device).then_some(last)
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

/// §7.1.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub items: Vec<String>,
    /// Parallel to `items`; `None` for a missing song.
    #[serde(default)]
    pub album_ids: Vec<Option<String>>,
    pub current_index: usize,
    pub position_ms: u64,
    /// The position when Segno wrote this object.
    pub position_ms_at: u64,
    #[serde(default)]
    pub state: QueueState,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: Repeat,
    pub station: Option<String>,
    pub playlist_id: Option<String>,
    pub now: Option<Now>,
    pub version: u64,
    pub played_at: Option<Time>,
    pub played_by: Option<PlayedBy>,
    pub lease: Option<Lease>,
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
    #[serde(default)]
    pub song_rating: u8,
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

/// `lease_id` is there only for the device that holds the lease.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub lease_id: Option<String>,
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    pub renew_ms: u64,
    pub granted_at: Option<Time>,
    pub expires_at: Option<Time>,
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
    pub online: bool,
    pub is_holder: bool,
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
    /// Segno ended its lease while it played; it may come back.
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

/// The answer to a command, an edit or a transfer (§7.9.5).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAnswer {
    pub outcome: Outcome,
    pub target: Option<PlayTarget>,
    /// With `PlayHere`: the lease this computer now holds.
    pub lease: Option<Lease>,
    pub queue: Option<Box<Queue>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Passed on to another device. Its result comes over the push channel.
    Sent,
    PlayHere,
    /// Done. Also `ignored`, which Segno never sends.
    #[serde(other)]
    Applied,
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

/// §7.9.8.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueCommand {
    pub command_id: String,
    pub queue_id: String,
    pub action: Action,
    #[serde(default)]
    pub args: Args,
    pub lease: Option<Lease>,
    pub playback: Option<Playback>,
    /// The device it was pressed on. `None` for what Segno does by itself: the station after the end of a queue.
    pub from: Option<Sender>,
    pub expires_at: Option<Time>,
}

/// The device a command comes from. One that is not whole must not cost the command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sender {
    pub device_id: String,
    pub device_name: String,
}

impl<'de> Deserialize<'de> for Sender {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let from = serde_json::Value::deserialize(deserializer)?;
        let text = |name| from[name].as_str().unwrap_or_default().to_owned();
        Ok(Self { device_id: text("deviceId"), device_name: text("deviceName") })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Stop,
    Play,
    Pause,
    Next,
    Previous,
    Seek,
    Jump,
    Load,
    Items,
    Switch,
    Takeover,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Args {
    pub index: Option<usize>,
    pub position_ms: Option<u64>,
    /// Of a `jump`: the song at `index`. Not every device names it.
    pub song_id: Option<String>,
    /// Of a `stop`: the lease that is gone.
    pub lease_id: Option<String>,
}

/// Where the other device is when this computer takes over.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    pub current_index: usize,
    pub position_ms: u64,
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
    /// Which one is meant when it is changed or deleted.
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
    fn the_live_view_is_written_as_it_was_read() {
        let time = "2026-12-22T04:00:00.123Z";
        same::<LiveView>(&json!({
            "queue": { "id": "q_1", "name": "", "items": ["a", "b"], "albumIds": ["x", null], "currentIndex": 0,
                "positionMs": 5, "positionMsAt": 6, "state": "playing", "finished": false, "shuffle": true,
                "repeat": "all", "station": null, "playlistId": null,
                "now": { "songId": "a", "title": "A", "artistName": "B", "artistId": null, "year": 1998, "albumId": "x",
                    "albumName": "X", "cover": { "id": "c", "generated": false }, "durationMs": 200_000,
                    "albumRating": 4, "songRating": 0 },
                "version": 7, "playedAt": time, "playedBy": { "deviceId": "d" },
                "lease": { "leaseId": null, "deviceId": "d", "deviceName": "Pixel", "renewMs": 30_000,
                    "grantedAt": time, "expiresAt": time } },
            "devices": [{ "deviceId": "d", "deviceName": "Pixel", "appName": "Segno", "kind": "phone", "online": true,
                "isHolder": true, "canPlay": true }],
            "playTarget": { "deviceId": "d", "deviceName": "Pixel" },
            "lastPlayer": { "deviceId": "d", "deviceName": "Pixel", "kind": "phone", "online": true, "state": "dropped" },
            "endOfQueue": { "stationId": "liked", "name": "Liked" },
            "nowPlayingAlbumId": "x"
        }));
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
    fn rgb_rejects_signed_and_malformed_hex() {
        for bad in ["#+12345", "#-12345", "#12345", "#1234567", "123456", "#gggggg"] {
            assert!(serde_json::from_value::<Rgb>(json!(bad)).is_err(), "{bad} should fail");
        }
    }
}
