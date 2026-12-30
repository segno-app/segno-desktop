//! What pages read: lists, details, search and covers (architecture §7). Order and progress are Segno's.

use std::{
    any::Any,
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
    task::{Context, Poll},
};

use jiff::civil::Date;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, de::DeserializeOwned};
use tokio::{
    runtime::Handle,
    sync::mpsc,
    task::{JoinHandle, JoinSet},
};

use crate::{
    api::{Album, Artist, Cover, Palette, Playlist, Progress, ResumePoint, Song, Time, WindowColors, Writer},
    best::best,
    covers::{Covers, Renditions},
    driver::Input,
    files::Kept as KeptFile,
    http::{Code, Error, Http},
    machine::{edit::Songs, lane::AddFailure},
    waveforms::Waveforms,
};

pub use crate::waveforms::Waveform;

/// `limits.pageSize` of the contract's examples. Segno answers a larger wish with an error, a smaller one always.
const PAGE: usize = 500;
/// The first page of a long list: more than a large window shows, and quickly made by Segno.
const START: usize = 120;
/// So many answers are remembered, the ones used last.
const KEPT: usize = 60;
/// Of each kind of a search.
const FOUND: usize = 20;
/// The most a search answers with at once (§5.6).
const MOST_FOUND: usize = 100;

/// Why a page cannot be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("Segno did not answer")]
    NoAnswer,
    /// It is not in the library any more.
    #[error("gone from the library")]
    Gone,
    #[error("Segno refused or answered something else")]
    Failed,
}

fn album_path(id: &str) -> String {
    format!("albums/{}?include=songs", crate::http::segment(id))
}

fn playlist_path(id: &str) -> String {
    format!("playlists/{}?include=songs", crate::http::segment(id))
}

impl From<ReadError> for AddFailure {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::NoAnswer => Self::NoAnswer,
            ReadError::Gone => Self::Gone,
            ReadError::Failed => Self::Failed,
        }
    }
}

impl ReadError {
    /// Whether the same question may be answered later.
    pub(crate) fn is_no_answer(error: &Error) -> bool {
        matches!(error, Error::NoAnswer(_) | Error::NotSegno | Error::Refused { code: Code::Unavailable, .. })
    }
}

impl From<Error> for ReadError {
    fn from(error: Error) -> Self {
        match error {
            error if Self::is_no_answer(&error) => Self::NoAnswer,
            Error::Refused { code: Code::NotFound, .. } => Self::Gone,
            error => {
                tracing::warn!(%error, "a page cannot be read");
                Self::Failed
            }
        }
    }
}

/// How Albums can be sorted (REQ-BRW-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlbumOrder {
    Added,
    Released,
    BestNew,
    Played,
    Title,
}

impl AlbumOrder {
    fn path(self) -> &'static str {
        match self {
            Self::Added => "albums?sort=added",
            Self::Released => "albums?sort=released",
            Self::BestNew => "albums?sort=highlights",
            Self::Played => "albums?sort=recent",
            Self::Title => "albums?sort=name",
        }
    }

    /// Under which heading an album stands in this order. Equal neighbours share one.
    pub fn heading(self, album: &Album, clock: &LocalClock) -> Heading {
        match self {
            Self::Added => clock.heading(album.created_at, false),
            // The playing album is on top also before its start counts.
            Self::Played if album.progress == Some(Progress::Playing) => Heading::Today,
            Self::Played => clock.heading(album.last_started_at, true),
            Self::Released => Heading::Year(album.release_date.map(|date| date.year).or(album.year)),
            Self::BestNew => {
                let date = album.release_date.or(album.original_release_date);
                Heading::Year(date.map(|date| date.year).or(album.year))
            }
            Self::Title if album.letter.is_empty() => Heading::Letter("#".into()),
            Self::Title => Heading::Letter(album.letter.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Heading {
    /// `#` or a letter.
    Letter(String),
    /// `None`: Segno does not know the year.
    Year(Option<i32>),
    /// Only in recently played, like yesterday.
    Today,
    Yesterday,
    /// Since Monday.
    ThisWeek,
    /// The rest of this month, which has this number.
    EarlierInMonth(u8),
    /// An earlier month of this year.
    Month(u8),
    UnknownDate,
}

/// The user's time zone. The apps know it: with `offset` the seconds it is ahead of UTC at a moment.
pub struct LocalClock<'a> {
    pub now: Time,
    pub offset: &'a dyn Fn(Time) -> i32,
}

impl<'a> LocalClock<'a> {
    pub fn now(offset: &'a dyn Fn(Time) -> i32) -> Self {
        let now = u64::try_from(jiff::Timestamp::now().as_millisecond()).unwrap_or_default();
        Self { now: Time(now), offset }
    }

    fn day(&self, time: Time) -> Option<Date> {
        let moment = jiff::Timestamp::from_millisecond(i64::try_from(time.0).ok()?).ok()?;
        let offset = jiff::tz::Offset::from_seconds((self.offset)(time)).ok()?;
        Some(offset.to_datetime(moment).date())
    }

    fn heading(&self, time: Option<Time>, days: bool) -> Heading {
        let (Some(day), Some(today)) = (time.and_then(|time| self.day(time)), self.day(self.now)) else {
            return Heading::UnknownDate;
        };
        let back = |days: i8| today.saturating_sub(jiff::Span::new().days(days));
        let month = day.month().unsigned_abs();
        match () {
            () if days && day >= today => Heading::Today,
            () if days && day >= back(1) => Heading::Yesterday,
            () if day >= back(today.weekday().to_monday_zero_offset()) => Heading::ThisWeek,
            () if day.year() != today.year() => Heading::Year(Some(day.year().into())),
            () if day.month() == today.month() => Heading::EarlierInMonth(month),
            () => Heading::Month(month),
        }
    }
}

/// A part of an artist's discography (REQ-BRW-05), in the order of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Albums,
    Eps,
    Singles,
    Live,
    Compilations,
    Soundtracks,
    Remixes,
    Demos,
    Bootlegs,
    Interviews,
    AppearsOn,
}

impl Section {
    /// Every album is in one, the first that fits.
    pub fn of(album: &Album) -> Self {
        let is = |types: &[&str]| album.release_types.iter().any(|kind| types.contains(&kind.as_str()));
        match () {
            () if album.appears_on => Self::AppearsOn,
            () if is(&["live", "concert recording"]) => Self::Live,
            () if is(&["compilation", "anthology"]) => Self::Compilations,
            () if is(&["soundtrack"]) => Self::Soundtracks,
            () if is(&["remix", "dj mix"]) => Self::Remixes,
            () if is(&["demo"]) => Self::Demos,
            () if is(&["bootleg"]) => Self::Bootlegs,
            () if is(&["interview"]) => Self::Interviews,
            () if is(&["ep"]) => Self::Eps,
            () if is(&["single"]) => Self::Singles,
            () => Self::Albums,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct AlbumPage {
    pub album: Arc<Album>,
    #[serde(default)]
    pub songs: Vec<Arc<Song>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct ArtistPage {
    pub artist: Arc<Artist>,
    /// The oldest first, `appears_on` last.
    #[serde(default)]
    pub albums: Vec<Arc<Album>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct PlaylistPage {
    pub playlist: Arc<Playlist>,
    #[serde(default)]
    pub songs: Vec<Arc<Song>>,
}

/// The beginning of a long list, to show until the whole is there.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Start<T> {
    pub items: Vec<Arc<T>>,
    /// Of the whole list. `None`: Segno does not say.
    pub total: Option<usize>,
}

/// The best match of every kind comes first.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Found {
    pub artists: Vec<Arc<Artist>>,
    pub albums: Vec<Arc<Album>>,
    pub songs: Vec<Arc<Song>>,
    /// How many there are of each kind.
    pub total: Totals,
    /// Enter opens the first of this kind. Only `search` says it.
    pub best: Option<FoundKind>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
pub struct Totals {
    pub artists: usize,
    pub albums: usize,
    pub songs: usize,
}

/// What a search is to find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize), serde(rename_all = "lowercase"))]
pub enum FoundKind {
    Artists,
    Albums,
    Songs,
}

/// A DJ, in Segno's words (§10.1).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(rename_all = "camelCase")]
pub struct Station {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    /// A keyword: `radio`, `sparkle`, `heart`, `leaf`, `bolt`, or a new one.
    #[serde(default)]
    pub icon: String,
    /// 0: there is nothing for it to play.
    #[serde(default)]
    pub album_count: usize,
}

/// An earlier queue (REQ-QUE-05), under the title every app gives it (§7.9.15).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize))]
#[serde(from = "Summary", rename_all = "camelCase")]
pub struct EarlierQueue {
    pub id: String,
    pub title: String,
    pub artist_name: String,
    /// Of the album it goes on in.
    pub cover: Option<Cover>,
    pub song_count: usize,
    pub played_at: Option<Time>,
    /// The device that played it last, else the one that changed it last.
    pub played_by: Option<Writer>,
    /// In the order they play. An album that comes back after another one is there twice.
    pub albums: Vec<QueuedAlbum>,
    /// Which of `albums` it goes on in. Those before it are played.
    pub resume: usize,
    /// The songs of that album before the one it goes on with.
    pub done: usize,
    /// It played to its end, and would start over.
    pub finished: bool,
}

/// Songs of one album that follow each other in a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize), serde(rename_all = "camelCase"))]
pub struct QueuedAlbum {
    /// A song alone has its own title.
    pub title: String,
    pub artist_name: String,
    pub cover: Option<Cover>,
    pub song_count: usize,
}

impl EarlierQueue {
    /// Which of its albums a row shows that has room for `whole` covers and a part of one more: from the one before the
    /// album it goes on in. That album is never the one cut off.
    #[must_use]
    pub fn in_sight(&self, whole: usize) -> Range<usize> {
        let count = self.albums.len();
        if count <= whole {
            return 0..count;
        }
        let latest = count - whole - 1;
        let start = if self.finished { 0 } else { self.resume.saturating_sub(1).min(latest) };
        let start =
            if !self.finished && self.resume >= start + whole { self.resume + 1 - whole } else { start };
        start..(start + whole + 1).min(count)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SummaryPlayback {
    #[serde(default)]
    index: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    id: String,
    #[serde(default)]
    name: String,
    playlist_id: Option<String>,
    station: Option<String>,
    playback: Option<SummaryPlayback>,
    #[serde(default)]
    current_index: usize,
    #[serde(default)]
    item_count: usize,
    played_at: Option<Time>,
    played_by: Option<Writer>,
    updated_by: Option<Writer>,
    #[serde(default)]
    finished: bool,
    #[serde(default)]
    runs: Vec<Run>,
}

const ARTISTS: &str = "artists?sort=name";

const QUEUES: &str = "queues?include=runs&limit=50";

/// The queues with songs, without the DJs'. The last one played comes first. `None` when nothing changed since `etag`,
/// which is then replaced.
pub(crate) async fn queues(
    http: &Http,
    etag: &mut Option<String>,
) -> Result<Option<Arc<[EarlierQueue]>>, Error> {
    let page = http.get_changed::<Page<EarlierQueue>>(QUEUES, etag).await?;
    let filled = |queue: &Arc<EarlierQueue>| (queue.song_count > 0).then(|| EarlierQueue::clone(queue));
    Ok(page.map(|page| page.items.iter().filter_map(filled).collect()))
}

/// §7.1.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    album_id: Option<String>,
    #[serde(default)]
    album_name: String,
    #[serde(default)]
    artist_name: String,
    cover: Option<Cover>,
    start: usize,
    count: usize,
    title: Option<String>,
}

impl From<Summary> for EarlierQueue {
    fn from(queue: Summary) -> Self {
        let current_index = queue.playback.map_or(queue.current_index, |playback| playback.index);
        let at = queue.runs.iter().rposition(|run| run.start <= current_index).unwrap_or_default();
        let run = queue.runs.get(at);
        // A pair of one album is no block, but it is an album run.
        let same = |other: Option<usize>| {
            let other = other.and_then(|other| queue.runs.get(other)).and_then(|run| run.album_id.as_ref());
            other.is_some() && other == run.and_then(|run| run.album_id.as_ref())
        };
        let in_album = run.is_some_and(|run| run.count > 1) || same(at.checked_sub(1)) || same(Some(at + 1));
        let title = match run {
            _ if queue.station.as_deref().is_some_and(|s| !s.is_empty()) && !queue.name.trim().is_empty() => {
                format!("{} DJ", queue.name.trim())
            }
            _ if queue.playlist_id.is_some() => queue.name,
            Some(Run { title: Some(title), .. }) if !in_album => title.clone(),
            Some(run) if run.album_id.is_some() => run.album_name.clone(),
            _ => queue.name,
        };
        let mut albums: Vec<QueuedAlbum> = Vec::new();
        let (mut last, mut resume, mut done) = (None, None, 0);
        // Songs that Segno no longer has are left out.
        for run in queue.runs.iter().filter(|run| run.album_id.is_some()) {
            match albums.last_mut().filter(|_| last == Some((&run.album_id, run.start))) {
                Some(album) => {
                    album.title.clone_from(&run.album_name);
                    album.song_count += run.count;
                }
                None => albums.push(QueuedAlbum {
                    title: run.title.as_ref().unwrap_or(&run.album_name).clone(),
                    artist_name: run.artist_name.clone(),
                    cover: run.cover.clone(),
                    song_count: run.count,
                }),
            }
            let end = run.start + run.count;
            last = Some((&run.album_id, end));
            if resume.is_none() && end > current_index {
                resume = Some(albums.len() - 1);
                let before = albums.last().map_or(0, |album| album.song_count - run.count);
                done = before + current_index.saturating_sub(run.start);
            }
        }
        Self {
            resume: resume.unwrap_or(albums.len().saturating_sub(1)),
            done,
            finished: queue.finished,
            albums,
            id: queue.id,
            title,
            artist_name: run.map(|run| run.artist_name.clone()).unwrap_or_default(),
            cover: run.and_then(|run| run.cover.clone()),
            song_count: queue.item_count,
            played_at: queue.played_at,
            played_by: queue.played_by.or(queue.updated_by),
        }
    }
}

/// The contract version that this core is built for (§2.6).
/// Whether this app and Segno fit together (§2.6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Versions {
    /// They do, or Segno does not say.
    #[default]
    Fit,
    AppTooOld,
    ServerTooOld,
}

/// The contract versions that Segno speaks. A list that cannot be read must not cost the rest of the answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "serde_json::Value")]
pub(crate) struct ApiVersions(Vec<u32>);

impl From<serde_json::Value> for ApiVersions {
    fn from(list: serde_json::Value) -> Self {
        Self(serde_json::from_value(list).unwrap_or_default())
    }
}

impl ApiVersions {
    pub fn versions(&self) -> Versions {
        match segno_core::api::check_api_versions(&self.0) {
            segno_core::api::ApiVersionCheck::Fit => Versions::Fit,
            segno_core::api::ApiVersionCheck::AppTooOld => Versions::AppTooOld,
            segno_core::api::ApiVersionCheck::ServerTooOld => Versions::ServerTooOld,
        }
    }
}

fn lenient_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// What `GET /server` says that this core uses (§3.6).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    #[serde(default)]
    pub covers: Renditions,
    #[serde(default)]
    pub software: Software,
    #[serde(default)]
    api_versions: ApiVersions,
    #[serde(default, deserialize_with = "lenient_option")]
    accents: Option<Accents>,
    #[serde(default, deserialize_with = "lenient_option")]
    window_colors: Option<WindowColorsFallback>,
}

/// What answers there, for About.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Software {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Accents {
    fallback: Option<Palette>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct WindowColorsFallback {
    fallback: Option<WindowColors>,
}

impl Server {
    pub fn fallback(&self) -> Option<Palette> {
        self.accents.as_ref()?.fallback
    }

    pub fn window_colors_fallback(&self) -> Option<WindowColors> {
        self.window_colors.as_ref()?.fallback
    }

    pub fn versions(&self) -> Versions {
        self.api_versions.versions()
    }
}

/// A read on its way, for any event loop. Dropping it ends it, so a page that is left asks for nothing more.
#[derive(Debug)]
#[must_use = "a read ends when it is dropped"]
pub struct Reading<T>(JoinHandle<Result<T, ReadError>>);

impl<T> Future for Reading<T> {
    type Output = Result<T, ReadError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Self::Output> {
        // The core has ended, or the read failed in an unknown way.
        Pin::new(&mut self.0).poll(context).map(|answer| answer.unwrap_or(Err(ReadError::NoAnswer)))
    }
}

impl<T> Drop for Reading<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Reads for pages. Cheap to clone.
#[derive(Clone)]
pub struct Library(Arc<Inner>);

struct Inner {
    http: Http,
    runtime: Handle,
    covers: Covers,
    /// Kept between two runs, so that covers on this computer are shown without asking. Read again after every new
    /// connection: Segno may have been updated meanwhile.
    renditions: Mutex<KeptFile<Option<Renditions>>>,
    /// Whoever asks for them the first time. The others wait.
    asking: tokio::sync::Mutex<()>,
    kept: Mutex<Answers>,
    /// The resume points that Segno told since the last gap, `None` for a deleted one. It answers 304 for a list of
    /// albums in which only these changed (§2.7).
    points: Mutex<HashMap<String, Option<ResumePoint>>>,
    waveforms: Waveforms,
    inputs: mpsc::UnboundedSender<Input>,
}

#[derive(Default)]
struct Answers {
    list: Vec<Kept>,
    /// How often events were missed. An answer that was asked for before that is not kept.
    gaps: u64,
}

/// An answer that is still good when Segno says so.
struct Kept {
    path: String,
    etag: Option<String>,
    answer: Arc<dyn Any + Send + Sync>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound(deserialize = "T: Deserialize<'de>"))]
struct Page<T> {
    items: Vec<Arc<T>>,
    #[serde(default)]
    total: usize,
    #[serde(default)]
    generation: String,
    #[serde(default)]
    cursor: String,
    #[serde(default)]
    has_more: bool,
}

impl Library {
    pub(crate) fn new(
        http: Http,
        covers: PathBuf,
        runtime: Handle,
        inputs: mpsc::UnboundedSender<Input>,
    ) -> Self {
        let inner = Inner {
            http,
            runtime,
            renditions: Mutex::new(KeptFile::open(covers.with_extension("json"))),
            asking: tokio::sync::Mutex::default(),
            covers: Covers::new(covers),
            kept: Mutex::default(),
            points: Mutex::default(),
            waveforms: Waveforms::new(),
            inputs,
        };
        let library = Self(Arc::new(inner));
        let cleaner = library.clone();
        library.0.runtime.spawn_blocking(move || cleaner.0.covers.clean());
        library
    }

    pub(crate) fn resume_moved(&self, album_id: &str, point: Option<&ResumePoint>) {
        let mut points = self.0.points.lock().unwrap_or_else(PoisonError::into_inner);
        points.insert(album_id.into(), point.cloned());
    }

    /// Any point may have moved, so the lists of albums are asked for anew.
    pub(crate) fn missed_events(&self) {
        self.0.points.lock().unwrap_or_else(PoisonError::into_inner).clear();
        let mut kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.gaps += 1;
        kept.list.retain(|kept| !kept.path.starts_with("albums?"));
    }

    /// The albums of a list, with the resume points of now.
    fn with_points(&self, mut albums: Vec<Arc<Album>>) -> Vec<Arc<Album>> {
        let points = self.0.points.lock().unwrap_or_else(PoisonError::into_inner);
        for album in &mut albums {
            let Some(point) = points.get(&album.id).filter(|point| **point != album.resume) else { continue };
            // A list that was just read can be ahead of the events.
            let time = |point: &Option<ResumePoint>| point.as_ref().and_then(|point| point.updated_at);
            if point.is_none() || time(point) >= time(&album.resume) {
                Arc::make_mut(album).resume.clone_from(point);
            }
        }
        albums
    }

    pub(crate) fn waveforms(&self) -> &Waveforms {
        &self.0.waveforms
    }

    pub(crate) fn http(&self) -> &Http {
        &self.0.http
    }

    /// The beginning of `albums`, for a page that shows nothing yet. It ends in the middle of a list that is then read
    /// whole with `albums`, and everything in it can have changed by then.
    pub fn albums_start(&self, order: AlbumOrder) -> Reading<Start<Album>> {
        self.read(async move |library| {
            let path = format!("{}&fields={}", order.path(), Album::FIELDS);
            if order == AlbumOrder::Played {
                return Ok(Start { items: library.started(&path, START).await?, total: None });
            }
            let Start { items, total } = library.start(&path).await?;
            Ok(Start { items: library.with_points(items), total })
        })
    }

    /// All albums in this order.
    pub fn albums(&self, order: AlbumOrder) -> Reading<Vec<Arc<Album>>> {
        self.read(async move |library| {
            let path = format!("{}&fields={}", order.path(), Album::FIELDS);
            if order == AlbumOrder::Played {
                library.started(&path, usize::MAX).await
            } else {
                Ok(library.with_points(library.list(&path).await?))
            }
        })
    }

    /// The first albums in this order, for a shelf.
    pub fn first_albums(&self, order: AlbumOrder, count: usize) -> Reading<Vec<Arc<Album>>> {
        self.read(async move |library| {
            let path = format!("{}&fields={}", order.path(), Album::FIELDS);
            if order == AlbumOrder::Played {
                return library.started(&path, count).await;
            }
            let page = library.get::<Page<Album>>(&format!("{path}&limit={count}")).await?;
            Ok(library.with_points(page.items.clone()))
        })
    }

    /// The beginning of `artists`, as `albums_start`.
    pub fn artists_start(&self) -> Reading<Start<Artist>> {
        self.read(async |library| library.start(ARTISTS).await)
    }

    pub fn artists(&self) -> Reading<Vec<Arc<Artist>>> {
        self.read(async |library| library.list(ARTISTS).await)
    }

    /// The artists of the albums started last (§5.2), at most as many as a page has.
    pub fn recent_artists(&self, count: usize) -> Reading<Vec<Arc<Artist>>> {
        let path = format!("artists?sort=recent&limit={}", count.min(PAGE));
        self.read(async move |library| Ok(library.get::<Page<Artist>>(&path).await?.items.clone()))
    }

    /// The queues that `Update::Queues` has, and those without songs.
    pub fn all_queues(&self) -> Reading<Vec<Arc<EarlierQueue>>> {
        self.read(async |library| Ok(library.get::<Page<EarlierQueue>>(QUEUES).await?.items.clone()))
    }

    /// Asked anew each time: Segno may have been updated.
    pub fn software(&self) -> Reading<Software> {
        self.read(async |library| Ok(library.server().await?.software))
    }

    /// Fallback window colours from `GET /server` (§6.9), when Segno provides them.
    pub fn window_colors_fallback(&self) -> Reading<Option<WindowColors>> {
        self.read(async |library| Ok(library.server().await?.window_colors_fallback()))
    }

    pub fn playlists(&self) -> Reading<Vec<Arc<Playlist>>> {
        self.read(async |library| library.list("playlists?sort=name").await)
    }

    pub fn album(&self, id: &str) -> Reading<Arc<AlbumPage>> {
        let path = album_path(id);
        self.read(async move |library| library.get(&path).await)
    }

    pub fn artist(&self, id: &str) -> Reading<Arc<ArtistPage>> {
        let path = format!("artists/{}?include=albums", crate::http::segment(id));
        self.read(async move |library| library.get(&path).await)
    }

    pub fn playlist(&self, id: &str) -> Reading<Arc<PlaylistPage>> {
        let path = playlist_path(id);
        self.read(async move |library| library.get(&path).await)
    }

    /// Which songs go into the queue for an album, one of its discs or a playlist.
    pub(crate) async fn song_ids(&self, of: &Songs) -> Result<Vec<String>, Error> {
        let ids = |songs: &[Arc<Song>]| songs.iter().map(|song| song.id.clone()).collect();
        Ok(match of {
            Songs::Ids(ids) => ids.clone(),
            Songs::Album(id) => ids(&self.get::<AlbumPage>(&album_path(id)).await?.songs),
            Songs::Disc { album_id, number } => {
                let page = self.get::<AlbumPage>(&album_path(album_id)).await?;
                let on_disc = page.songs.iter().filter(|song| song.disc.unwrap_or(1).max(1) == *number);
                on_disc.map(|song| song.id.clone()).collect()
            }
            Songs::Playlist(id) => ids(&self.get::<PlaylistPage>(&playlist_path(id)).await?.songs),
            // Segno adds an artist's albums by itself.
            Songs::Artist { .. } => Vec::new(),
        })
    }

    /// How loud a song is from its beginning to its end, for a seek bar: that of the playing song and the next one, not
    /// those of a list. Segno may still have to compute it: the reading waits for that, for as long as it takes. `None`:
    /// Segno has none for this song.
    pub fn waveform(&self, song_id: &str) -> Reading<Option<Waveform>> {
        let song_id = song_id.to_owned();
        self.read(async move |library| library.0.waveforms.read(&library.0.http, &song_id).await)
    }

    /// The DJs, in Segno's order (§10.1).
    pub fn stations(&self) -> Reading<Vec<Station>> {
        #[derive(Deserialize)]
        struct Answer {
            stations: Vec<Station>,
        }
        self.read(async |library| Ok(library.0.http.get::<Answer>("autodj/stations").await?.stations))
    }

    /// Undo after Dislike (REQ-QUE-07).
    pub fn undo_dislike(&self, station: &str, album_id: &str) -> Reading<()> {
        let path =
            format!("autodj/{}/dislikes/{}", crate::http::segment(station), crate::http::segment(album_id));
        self.read(async move |library| library.0.http.delete(&path).await)
    }

    /// Makes a playlist of this queue, also when another one is live by now.
    pub fn save_queue(&self, name: &str, queue_id: &str) -> Reading<Playlist> {
        let body = serde_json::json!({ "name": name, "queueId": queue_id });
        self.read(async move |library| library.0.http.post("live/save-as-playlist", &body).await)
    }

    /// Deletes a playlist for good (last-write-wins in Connect v2).
    pub fn delete_playlist(&self, id: &str, _version: u64) -> Reading<bool> {
        let path = format!("playlists/{}", crate::http::segment(id));
        self.read(async move |library| match library.0.http.delete(&path).await {
            // Somebody else has deleted it, or the answer to an earlier try was lost.
            Err(error) if error.code() == Some(&Code::NotFound) => Ok(true),
            answer => answer.map(|()| true),
        })
    }

    /// Finds what has every word of `text`, also when it is only the beginning of a word: the first of each kind.
    pub fn search(&self, text: &str) -> Reading<Found> {
        self.find(text, None, 0, FOUND)
    }

    /// More of one kind, from the one at `offset` on. The other kinds stay empty.
    pub fn search_more(&self, text: &str, kind: FoundKind, offset: usize, count: usize) -> Reading<Found> {
        self.find(text, Some(kind), offset, count.clamp(1, MOST_FOUND))
    }

    fn find(&self, text: &str, kind: Option<FoundKind>, offset: usize, count: usize) -> Reading<Found> {
        #[derive(Deserialize)]
        struct Answer {
            artists: Option<Page<Artist>>,
            albums: Option<Page<Album>>,
            songs: Option<Page<Song>>,
        }
        fn parts<T>(page: Option<Page<T>>) -> (Vec<Arc<T>>, usize) {
            page.map(|page| (page.items, page.total)).unwrap_or_default()
        }
        let kinds = match kind {
            None => "artist,album,song",
            Some(FoundKind::Artists) => "artist",
            Some(FoundKind::Albums) => "album",
            Some(FoundKind::Songs) => "song",
        };
        let text = text.trim().to_owned();
        let words = utf8_percent_encode(&text, NON_ALPHANUMERIC).to_string();
        self.read(async move |library| {
            if words.is_empty() {
                return Ok(Found::default());
            }
            let path = format!("search?q={words}&types={kinds}&limit={count}&offset={offset}");
            let answer: Answer = library.0.http.get(&path).await?;
            let (artists, albums, songs) = (parts(answer.artists), parts(answer.albums), parts(answer.songs));
            let total = Totals { artists: artists.1, albums: albums.1, songs: songs.1 };
            let found = Found { artists: artists.0, albums: albums.0, songs: songs.0, total, best: None };
            let best = if kind.is_none() { best(&text, &found) } else { None };
            Ok(Found { best, ..found })
        })
    }

    /// How wide Segno's picture is when a cover is asked for with `pixels`: the same for all that get the same file.
    /// The original has `u32::MAX`. Before Segno's first answer it is `pixels`.
    pub fn cover_size(&self, pixels: u32) -> u32 {
        self.known_renditions().map_or(pixels, |known| known.size_for(pixels).unwrap_or(u32::MAX))
    }

    /// The file of a cover that is `pixels` wide on the screen.
    pub fn cover(&self, cover: &Cover, pixels: u32) -> Reading<PathBuf> {
        self.cover_file(cover, pixels, false)
    }

    /// The colours of a whole window for a cover (§6.9), for covers outside a payload. `None`: Segno has none for
    /// this cover, or does not compute them.
    pub fn window_colors(&self, cover_id: &str) -> Reading<Option<WindowColors>> {
        let path = format!("covers/{}/window-colors", crate::http::segment(cover_id));
        self.read(async move |library| match library.get::<WindowColors>(&path).await {
            Ok(colors) => Ok(Some(*colors)),
            Err(error)
                if matches!(error.code(), Some(Code::NotFound))
                    || matches!(error.code(), Some(Code::Other(code)) if code == "404") =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        })
    }

    /// The same once more, after its file turned out to be damaged.
    pub fn cover_again(&self, cover: &Cover, pixels: u32) -> Reading<PathBuf> {
        self.cover_file(cover, pixels, true)
    }

    fn cover_file(&self, cover: &Cover, pixels: u32, again: bool) -> Reading<PathBuf> {
        let cover = cover.clone();
        self.read(async move |library| {
            let renditions = library.renditions().await?;
            library.0.covers.file(&library.0.http, &renditions, &cover, pixels, again).await
        })
    }

    fn known_renditions(&self) -> Option<Renditions> {
        self.0.renditions.lock().unwrap_or_else(PoisonError::into_inner).value.clone()
    }

    async fn renditions(&self) -> Result<Renditions, Error> {
        if let Some(known) = self.known_renditions() {
            return Ok(known);
        }
        let _one = self.0.asking.lock().await;
        if let Some(known) = self.known_renditions() {
            return Ok(known);
        }
        Ok(self.server().await?.covers)
    }

    pub(crate) async fn server(&self) -> Result<Server, Error> {
        let server = self.0.http.get::<Server>("server").await?;
        let mut known = self.0.renditions.lock().unwrap_or_else(PoisonError::into_inner);
        if known.value.as_ref() != Some(&server.covers) {
            known.value = Some(server.covers.clone());
            known.save();
        }
        Ok(server)
    }

    fn read<T, F>(&self, read: impl FnOnce(Self) -> F) -> Reading<T>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, Error>> + Send + 'static,
    {
        let (read, inputs) = (read(self.clone()), self.0.inputs.clone());
        Reading(self.0.runtime.spawn(async move {
            read.await.map_err(|error| {
                if error.code() == Some(&Code::Unauthorized) {
                    let _ = inputs.send(Input::Unauthorized);
                }
                error.into()
            })
        }))
    }

    /// The first page of an offset list.
    async fn start<T: DeserializeOwned + Send + Sync + 'static>(
        &self,
        path: &str,
    ) -> Result<Start<T>, Error> {
        let page = self.get::<Page<T>>(&format!("{path}&limit={START}&offset=0")).await?;
        Ok(Start { items: page.items.clone(), total: Some(page.total) })
    }

    /// A whole offset list (§2.5).
    async fn list<T: DeserializeOwned + Send + Sync + 'static>(
        &self,
        path: &str,
    ) -> Result<Vec<Arc<T>>, Error> {
        let (items, fits) = self.pages(path).await?;
        if fits {
            return Ok(items);
        }
        tracing::info!("the library changed while it was read");
        // Should it change once more, Segno says so with `library.changed`, and all is read again.
        Ok(self.pages(path).await?.0)
    }

    /// Its pages, the first one alone, because it says how many there are. `false`: they are not of the same list.
    async fn pages<T: DeserializeOwned + Send + Sync + 'static>(
        &self,
        path: &str,
    ) -> Result<(Vec<Arc<T>>, bool), Error> {
        let first = self.get::<Page<T>>(&format!("{path}&limit={START}&offset=0")).await?;
        // They end with this read.
        let mut reads = JoinSet::new();
        for (index, offset) in (START..first.total).step_by(PAGE).enumerate() {
            let (library, path) = (self.clone(), format!("{path}&limit={PAGE}&offset={offset}"));
            reads.spawn(async move { (index, library.get::<Page<T>>(&path).await) });
        }
        let mut rest = Vec::new();
        while let Some(read) = reads.join_next().await {
            let (index, page) = read.map_err(|_| Error::Unexpected("a page is missing".into()))?;
            rest.push((index, page?));
        }
        rest.sort_unstable_by_key(|(index, _)| *index);
        let is_same = |page: &Page<T>| (&page.generation, page.total) == (&first.generation, first.total);
        let fits = rest.iter().all(|(_, page)| is_same(page));
        let items = first.items.iter().chain(rest.iter().flat_map(|(_, page)| &page.items));
        Ok((items.cloned().collect(), fits))
    }

    /// The cursor list of started albums. Never with an ETag: that leaves out the resume points (§2.7).
    async fn started(&self, path: &str, count: usize) -> Result<Vec<Arc<Album>>, Error> {
        let (mut items, mut cursor) = (Vec::new(), String::new());
        loop {
            let limit = (count - items.len()).min(PAGE);
            let page: Page<Album> = self.0.http.get(&format!("{path}&limit={limit}{cursor}")).await?;
            items.extend(page.items);
            if !page.has_more || items.len() >= count || page.cursor.is_empty() {
                return Ok(items);
            }
            cursor = format!("&cursor={}", utf8_percent_encode(&page.cursor, NON_ALPHANUMERIC));
        }
    }

    /// Asks whether the answer known from before is still good.
    async fn get<T: DeserializeOwned + Send + Sync + 'static>(&self, path: &str) -> Result<Arc<T>, Error> {
        let (known, gaps) = {
            let kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
            let found = kept.list.iter().find(|kept| kept.path == path);
            let known =
                found.and_then(|kept| Some((kept.etag.clone(), kept.answer.clone().downcast::<T>().ok()?)));
            (known, kept.gaps)
        };
        let (mut etag, answer) = known.unzip();
        let mut etag = etag.take().flatten();
        let answer = match (self.0.http.get_changed::<T>(path, &mut etag).await?, answer) {
            (Some(new), _) => Arc::new(new),
            (None, Some(old)) => old,
            (None, None) => return Err(Error::Unexpected("304 for a first question".into())),
        };
        let mut kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.gaps == gaps {
            kept.list.retain(|kept| kept.path != path);
            kept.list.push(Kept { path: path.into(), etag, answer: answer.clone() });
            let too_many = kept.list.len().saturating_sub(KEPT);
            kept.list.drain(..too_many);
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(text: &str) -> Time {
        serde_json::from_value(text.into()).unwrap()
    }

    fn album(json: serde_json::Value) -> Arc<Album> {
        let mut whole = serde_json::json!({ "id": "al" });
        whole.as_object_mut().unwrap().extend(json.as_object().unwrap().clone());
        Arc::new(serde_json::from_value(whole).unwrap())
    }

    #[cfg(feature = "serialize")]
    #[test]
    fn what_the_core_makes_itself_is_written_in_the_same_way() {
        let found = Found { best: Some(FoundKind::Albums), ..Found::default() };
        let expected = serde_json::json!({ "artists": [], "albums": [], "songs": [],
            "total": { "artists": 0, "albums": 0, "songs": 0 }, "best": "albums" });
        assert_eq!(serde_json::to_value(found).unwrap(), expected);

        let queue = serde_json::json!({ "id": "q", "name": "Q", "itemCount": 2, "playedAt": "2026-12-22T04:00:00Z",
            "runs": [{ "albumId": "x", "albumName": "X", "artistName": "B", "start": 0, "count": 2 }] });
        let queue: EarlierQueue = serde_json::from_value(queue).unwrap();
        let expected = serde_json::json!({ "id": "q", "title": "X", "artistName": "B", "cover": null, "songCount": 2,
            "playedAt": "2026-12-22T04:00:00Z", "playedBy": null, "resume": 0, "done": 0, "finished": false,
            "albums": [{ "title": "X", "artistName": "B", "cover": null, "songCount": 2 }] });
        assert_eq!(serde_json::to_value(queue).unwrap(), expected);
    }

    /// REQ-SES-09
    #[test]
    fn who_is_too_old() {
        for (server, expected) in [
            (r#"{"id":"s","apiVersions":[2]}"#, Versions::Fit),
            (r#"{"id":"s","apiVersions":[1,2,3]}"#, Versions::Fit),
            (r#"{"id":"s","apiVersions":[3,4]}"#, Versions::AppTooOld),
            (r#"{"id":"s","apiVersions":[1]}"#, Versions::ServerTooOld),
            (r#"{"id":"s","apiVersions":[]}"#, Versions::Fit),
            (r#"{"id":"s"}"#, Versions::Fit),
            (r#"{"id":"s","apiVersions":null}"#, Versions::Fit),
            (r#"{"id":"s","apiVersions":[3,-1]}"#, Versions::Fit),
        ] {
            assert_eq!(serde_json::from_str::<Server>(server).unwrap().versions(), expected, "{server}");
        }
    }

    #[test]
    fn server_window_colors_fallback() {
        let with = r##"{"id":"s","windowColors":{"fallback":{"algorithm":"segno-window-colors","version":1,"scheme":"dark","ground":"#16171A","ink":"#F2F2F5","accent":"#68BEC7"}}}"##;
        let fallback = serde_json::from_str::<Server>(with).unwrap().window_colors_fallback().unwrap();
        assert_eq!(fallback.scheme, crate::api::WindowScheme::Dark);
        assert_eq!(fallback.ground, crate::api::Rgb(0x16, 0x17, 0x1A));
        for absent in [r#"{"id":"s"}"#, r#"{"id":"s","windowColors":null}"#] {
            assert_eq!(serde_json::from_str::<Server>(absent).unwrap().window_colors_fallback(), None);
        }
    }

    #[test]
    fn headings_of_the_orders() {
        let albums = [
            serde_json::json!({ "letter": "#", "year": 1999, "createdAt": "2026-11-30T10:00:00Z" }),
            serde_json::json!({ "letter": "A", "year": 1999, "createdAt": "2026-11-01T10:00:00Z" }),
            serde_json::json!({ "letter": "A", "year": 1990, "releaseDate": { "year": 1998 }, "createdAt": "2025-11-01T10:00:00Z" }),
            serde_json::json!({ "letter": "B" }),
        ]
        .map(album);
        let clock = LocalClock { now: moment("2026-12-22T12:00:00Z"), offset: &|_| 0 };
        let starts = |order: AlbumOrder| {
            let mut headings: Vec<_> =
                albums.iter().map(|album| order.heading(album, &clock)).enumerate().collect();
            headings.dedup_by(|next, last| next.1 == last.1);
            headings
        };
        let letter = |letter: &str| Heading::Letter(letter.into());
        assert_eq!(starts(AlbumOrder::Title), [(0, letter("#")), (1, letter("A")), (3, letter("B"))]);
        let years =
            [(0, Heading::Year(Some(1999))), (2, Heading::Year(Some(1998))), (3, Heading::Year(None))];
        assert_eq!(starts(AlbumOrder::Released), years);
        assert_eq!(
            starts(AlbumOrder::Added),
            [(0, Heading::Month(11)), (2, Heading::Year(Some(2025))), (3, Heading::UnknownDate)]
        );
        let reissue = album(serde_json::json!({ "year": 1999, "originalReleaseDate": { "year": 1973 } }));
        assert_eq!(AlbumOrder::Released.heading(&reissue, &clock), Heading::Year(Some(1999)));
        assert_eq!(AlbumOrder::BestNew.heading(&reissue, &clock), Heading::Year(Some(1973)));
    }

    #[test]
    fn headings_of_dates() {
        // A Tuesday, an hour ahead of UTC in winter and two in summer.
        let summer = moment("2026-10-25T01:00:00Z");
        let offset = |time| if time < summer { 7200 } else { 3600 };
        let clock = LocalClock { now: moment("2026-12-22T19:00:00Z"), offset: &offset };
        let of = |days, time| clock.heading(Some(moment(time)), days);
        assert_eq!(of(true, "2026-12-21T23:00:00Z"), Heading::Today);
        assert_eq!(of(true, "2026-12-21T22:59:59Z"), Heading::Yesterday);
        assert_eq!(of(true, "2026-12-20T23:00:00Z"), Heading::Yesterday);
        assert_eq!(of(true, "2026-12-20T22:59:59Z"), Heading::EarlierInMonth(12));
        assert_eq!(of(false, "2026-12-22T18:00:00Z"), Heading::ThisWeek);
        assert_eq!(of(false, "2026-12-20T23:00:00Z"), Heading::ThisWeek);
        assert_eq!(of(false, "2026-12-20T22:59:59Z"), Heading::EarlierInMonth(12));
        assert_eq!(of(false, "2026-11-30T22:59:59Z"), Heading::Month(11));
        assert_eq!(of(false, "2026-07-31T22:00:00Z"), Heading::Month(8), "summer time");
        assert_eq!(of(false, "2025-12-31T21:59:59Z"), Heading::Year(Some(2025)));
        // Monday belongs to the week it begins, and the week may reach back over the new year.
        let clock = LocalClock { now: moment("2027-01-01T12:00:00Z"), offset: &|_| 0 };
        assert_eq!(clock.heading(Some(moment("2026-12-28T00:00:00Z")), false), Heading::ThisWeek);
        let playing = album(serde_json::json!({ "progress": "playing" }));
        assert_eq!(AlbumOrder::Played.heading(&playing, &clock), Heading::Today);
    }

    #[test]
    fn titles_of_earlier_queues() {
        let title = |index: usize, playlist: Option<&str>| {
            let json = serde_json::json!({ "id": "q", "name": "Mine", "currentIndex": index, "playlistId": playlist,
                "runs": [
                    { "albumId": "a", "albumName": "Block", "start": 0, "count": 3 },
                    { "albumId": "b", "albumName": "Pair", "start": 3, "count": 1, "title": "One" },
                    { "albumId": "b", "albumName": "Pair", "start": 4, "count": 1, "title": "Two" },
                    { "albumId": null, "start": 5, "count": 2 },
                    { "albumId": "c", "albumName": "Other", "start": 7, "count": 1, "title": "Single" } ] });
            serde_json::from_value::<EarlierQueue>(json).unwrap().title
        };
        let titles = [0, 2, 3, 4, 5, 7].map(|index| title(index, None));
        assert_eq!(titles, ["Block", "Block", "Pair", "Pair", "Mine", "Single"]);
        assert_eq!(title(0, Some("pl")), "Mine");
        let dj_json = serde_json::json!({ "id": "q", "name": "Liked", "station": "liked", "currentIndex": 0,
            "runs": [{ "albumId": "a", "albumName": "Block", "start": 0, "count": 3 }] });
        assert_eq!(serde_json::from_value::<EarlierQueue>(dj_json).unwrap().title, "Liked DJ");
    }

    #[test]
    fn albums_of_earlier_queues() {
        let queue = |index: usize, finished: bool| {
            let json = serde_json::json!({ "id": "q", "currentIndex": index, "finished": finished, "runs": [
                { "albumId": "a", "albumName": "Block", "start": 0, "count": 3 },
                { "albumId": "b", "albumName": "Pair", "start": 3, "count": 1, "title": "One" },
                { "albumId": "b", "albumName": "Pair", "start": 4, "count": 1, "title": "Two" },
                { "albumId": null, "start": 5, "count": 2 },
                { "albumId": "b", "albumName": "Pair", "start": 7, "count": 1, "title": "Three" },
                { "albumId": "a", "albumName": "Block", "start": 8, "count": 4 } ] });
            serde_json::from_value::<EarlierQueue>(json).unwrap()
        };
        let albums = queue(0, false).albums;
        let albums: Vec<_> = albums.iter().map(|album| (album.title.as_str(), album.song_count)).collect();
        assert_eq!(albums, [("Block", 3), ("Pair", 2), ("Three", 1), ("Block", 4)]);
        let at =
            [0, 2, 3, 4, 5, 7, 10, 12].map(|index| (queue(index, false).resume, queue(index, false).done));
        assert_eq!(at, [(0, 0), (0, 2), (1, 0), (1, 1), (2, 0), (2, 0), (3, 2), (3, 0)]);

        let sight = |count: usize, resume: usize, finished: bool| {
            let mut queue = queue(0, finished);
            queue.albums = vec![queue.albums[0].clone(); count];
            queue.resume = resume;
            queue.in_sight(5)
        };
        assert_eq!(sight(0, 0, false), 0..0);
        assert_eq!(sight(5, 4, false), 0..5);
        assert_eq!(sight(6, 0, false), 0..6);
        assert_eq!(sight(6, 5, false), 1..6, "whole, so it ends there");
        assert_eq!(sight(9, 0, false), 0..6);
        assert_eq!(sight(9, 3, false), 2..8);
        assert_eq!(sight(9, 7, false), 3..9);
        assert_eq!(sight(9, 8, false), 4..9);
        assert_eq!(sight(9, 8, true), 0..6);
    }

    #[test]
    fn who_wrote_what() {
        let writer = |id: &str| serde_json::json!({ "deviceId": id, "deviceName": "Pixel", "kind": null });
        let by = |played: Option<&str>| {
            let json =
                serde_json::json!({ "id": "q", "playedBy": played.map(writer), "updatedBy": writer("web") });
            let queue: EarlierQueue = serde_json::from_value(json).unwrap();
            queue.played_by.map(|writer| (writer.device_id, writer.kind))
        };
        assert_eq!(by(Some("phone")), Some(("phone".into(), None)));
        assert_eq!(by(None), Some(("web".into(), None)), "never played");
        let album =
            album(serde_json::json!({ "edition": { "title": "Deluxe", "year": 2012 }, "isCompilation": true,
            "artists": [{ "id": "ar", "name": "Slayer" }], "resume": { "targetId": "al",
            "songId": "so", "index": 0, "positionMs": 5, "updatedAt": "2026-12-22T10:00:00Z",
            "updatedBy": { "deviceId": "car", "deviceName": "Car", "kind": "car" } } }));
        let edition = album.edition.as_ref().unwrap();
        assert_eq!((edition.title.as_deref(), edition.year), (Some("Deluxe"), Some(2012)));
        assert!(album.is_compilation && album.artists[0].id == "ar");
        assert_eq!(album.resume.as_ref().unwrap().updated_by.as_ref().unwrap().device_id, "car");
    }

    #[test]
    fn pictures_of_a_playlist() {
        let covers = |json: serde_json::Value| {
            let mut whole = serde_json::json!({ "id": "pl", "owner": { "id": "u", "name": "Ann" } });
            whole.as_object_mut().unwrap().extend(json.as_object().unwrap().clone());
            serde_json::from_value::<Playlist>(whole).unwrap().mosaic.map(|covers| covers.len())
        };
        assert_eq!(covers(serde_json::json!({ "cover": { "id": "pg" }, "mosaic": null })), None);
        assert_eq!(
            covers(serde_json::json!({ "cover": null, "mosaic": [{ "id": "a" }, { "id": "b" }] })),
            Some(2)
        );
    }

    #[test]
    fn sections_of_a_discography() {
        let section = |types: &[&str], appears_on| {
            Section::of(&album(serde_json::json!({ "releaseTypes": types, "appearsOn": appears_on })))
        };
        let cases: [(&[&str], Section); 18] = [
            (&[], Section::Albums),
            (&["album"], Section::Albums),
            (&["unknown"], Section::Albums),
            (&["ep"], Section::Eps),
            (&["single"], Section::Singles),
            (&["single", "ep"], Section::Eps),
            (&["live"], Section::Live),
            (&["concert recording"], Section::Live),
            (&["compilation"], Section::Compilations),
            (&["anthology"], Section::Compilations),
            (&["soundtrack"], Section::Soundtracks),
            (&["remix"], Section::Remixes),
            (&["dj mix"], Section::Remixes),
            (&["demo"], Section::Demos),
            (&["bootleg"], Section::Bootlegs),
            (&["interview"], Section::Interviews),
            // The first that fits.
            (&["album", "compilation", "live"], Section::Live),
            (&["ep", "remix"], Section::Remixes),
        ];
        for (types, expected) in cases {
            assert_eq!(section(types, false), expected, "{types:?}");
            assert_eq!(section(types, true), Section::AppearsOn, "{types:?}");
        }
    }

    #[test]
    fn server_ignores_malformed_colours_without_losing_versions() {
        let server: Server = serde_json::from_value(serde_json::json!({
            "id": "srv_1",
            "software": { "name": "Segno", "version": "0.43.0" },
            "apiVersions": [2],
            "accents": { "fallback": "bad" },
            "windowColors": { "fallback": { "scheme": "dark", "ground": "bad" } }
        }))
        .unwrap();
        assert_eq!(server.software.version, "0.43.0");
        assert_eq!(server.versions(), Versions::Fit);
        assert_eq!(server.fallback(), None);
        assert_eq!(server.window_colors_fallback(), None);
    }

    #[test]
    fn path_segments_encode_traversal_and_query_characters() {
        assert_eq!(album_path("al_1-a~b"), "albums/al_1-a~b?include=songs");
        assert_eq!(album_path("../other?x=1#y"), "albums/%2E%2E%2Fother%3Fx%3D1%23y?include=songs");
    }
}
