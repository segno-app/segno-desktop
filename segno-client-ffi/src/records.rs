//! The core's data as plain records. Colours are 0xRRGGBB, times are milliseconds since 1970 on Segno's clock.

use std::sync::Arc;

use segno_client::{
    api::{self, Rgb},
    colour, library,
    machine::{Facts, holder, list, live},
};

pub fn number(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn rgb(Rgb(r, g, b): Rgb) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Cover {
    pub id: String,
    pub generated: bool,
}

impl From<&api::Cover> for Cover {
    fn from(cover: &api::Cover) -> Self {
        Self { id: cover.id.clone(), generated: cover.generated }
    }
}

impl From<Cover> for api::Cover {
    fn from(cover: Cover) -> Self {
        Self { id: cover.id, generated: cover.generated }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct Palette {
    pub raw: u32,
    pub text: u32,
    pub on_accent: u32,
    pub backdrop: u32,
    pub strength: f64,
}

impl From<api::Palette> for Palette {
    fn from(palette: api::Palette) -> Self {
        Self {
            raw: rgb(palette.raw),
            text: rgb(palette.text),
            on_accent: rgb(palette.on_accent),
            backdrop: rgb(palette.backdrop.color),
            strength: palette.backdrop.strength,
        }
    }
}

impl From<Palette> for api::Palette {
    fn from(palette: Palette) -> Self {
        let rgb = |value: u32| {
            let [_, r, g, b] = value.to_be_bytes();
            Rgb(r, g, b)
        };
        Self {
            raw: rgb(palette.raw),
            text: rgb(palette.text),
            on_accent: rgb(palette.on_accent),
            backdrop: api::Glow { color: rgb(palette.backdrop), strength: palette.strength },
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Colour {
    pub palette: Palette,
    pub cover: Option<Cover>,
}

impl From<colour::Colour> for Colour {
    fn from(colour: colour::Colour) -> Self {
        Self { palette: colour.palette.into(), cover: colour.cover.as_ref().map(Into::into) }
    }
}

/// What the page in front has to say about the colour.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Showing {
    Playing,
    Loading,
    Own { cover: Option<Cover>, palette: Option<Palette> },
}

impl From<Showing> for colour::Showing {
    fn from(showing: Showing) -> Self {
        match showing {
            Showing::Playing => Self::Playing,
            Showing::Loading => Self::Loading,
            Showing::Own { cover, palette } => {
                Self::Own { cover: cover.map(Into::into), palette: palette.map(Into::into) }
            }
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Credit {
    pub text: String,
    pub artist_id: Option<String>,
}

/// An artist an album belongs to, also when no part of the credit leads to one.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AlbumArtist {
    pub id: String,
    pub name: String,
}

fn credits(credits: &[api::Credit]) -> Vec<Credit> {
    let one =
        |credit: &api::Credit| Credit { text: credit.text.clone(), artist_id: credit.artist_id.clone() };
    credits.iter().map(one).collect()
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Disc {
    pub number: u32,
    pub title: Option<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Progress {
    Playing,
    Unfinished,
    Finished,
    Other,
}

/// A device that wrote something, as it was called then.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Writer {
    pub device_id: String,
    pub device_name: String,
    /// Nothing: Segno does not know the device any more.
    pub kind: Option<Kind>,
}

impl From<&api::Writer> for Writer {
    fn from(writer: &api::Writer) -> Self {
        Self {
            device_id: writer.device_id.clone(),
            device_name: writer.device_name.clone(),
            kind: writer.kind.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ResumePoint {
    pub song_id: String,
    pub index: u32,
    pub position_ms: u64,
    pub song_duration_ms: u64,
    pub updated_at: Option<u64>,
    pub updated_by: Option<Writer>,
}

/// A part of an artist's discography, in the order of the page.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub letter: String,
    pub artist_name: String,
    pub credit: Vec<Credit>,
    pub artists: Vec<AlbumArtist>,
    /// By Various Artists, so its songs say who performs them.
    pub is_compilation: bool,
    /// Of this release, else of the album.
    pub year: Option<i32>,
    pub original_year: Option<i32>,
    pub release_types: Vec<String>,
    pub genres: Vec<String>,
    pub record_label: Option<String>,
    pub catalog_number: Option<String>,
    /// Only on the album's own page, like the label and the rest of the facts.
    pub edition_title: Option<String>,
    pub edition_year: Option<i32>,
    pub media: Option<String>,
    pub audio_format: Option<String>,
    pub song_count: u32,
    pub duration_ms: u64,
    pub discs: Vec<Disc>,
    pub cover: Option<Cover>,
    pub accent: Option<Palette>,
    pub created_at: Option<u64>,
    pub user_rating: u8,
    pub play_count: u32,
    pub last_listened_at: Option<u64>,
    /// When it was last started as an album. Recently Played follows it.
    pub last_started_at: Option<u64>,
    pub progress: Option<Progress>,
    pub resume: Option<ResumePoint>,
    pub section: Section,
}

impl From<&Arc<api::Album>> for Album {
    fn from(album: &Arc<api::Album>) -> Self {
        let disc = |disc: &api::Disc| Disc {
            number: disc.disc,
            title: disc.title.clone(),
            duration_ms: disc.duration_ms,
        };
        let artist =
            |artist: &api::AlbumArtist| AlbumArtist { id: artist.id.clone(), name: artist.name.clone() };
        let resume = |resume: &api::ResumePoint| ResumePoint {
            song_id: resume.song_id.clone(),
            index: number(resume.index),
            position_ms: resume.position_ms,
            song_duration_ms: resume.song_duration_ms,
            updated_at: resume.updated_at.map(|time| time.0),
            updated_by: resume.updated_by.as_ref().map(Into::into),
        };
        Self {
            id: album.id.clone(),
            name: album.name.clone(),
            letter: album.letter.clone(),
            artist_name: album.artist_name.clone(),
            credit: credits(&album.credit),
            artists: album.artists.iter().map(artist).collect(),
            is_compilation: album.is_compilation,
            year: album.release_date.map(|date| date.year).or(album.year),
            original_year: album.original_release_date.map(|date| date.year),
            release_types: album.release_types.clone(),
            genres: album.genres.clone(),
            record_label: album.record_label.clone(),
            catalog_number: album.catalog_number.clone(),
            edition_title: album.edition.as_ref().and_then(|edition| edition.title.clone()),
            edition_year: album.edition.as_ref().and_then(|edition| edition.year),
            media: album.media.clone(),
            audio_format: album.audio_format.clone(),
            song_count: number(album.song_count),
            duration_ms: album.duration_ms,
            discs: album.discs.iter().map(disc).collect(),
            cover: album.cover.as_ref().map(Into::into),
            accent: album.accent.map(Into::into),
            created_at: album.created_at.map(|time| time.0),
            user_rating: album.user_rating,
            play_count: album.play_count,
            last_listened_at: album.last_listened_at.map(|time| time.0),
            last_started_at: album.last_started_at.map(|time| time.0),
            progress: album.progress.map(|progress| match progress {
                api::Progress::Playing => Progress::Playing,
                api::Progress::Unfinished => Progress::Unfinished,
                api::Progress::Finished => Progress::Finished,
                api::Progress::Other => Progress::Other,
            }),
            resume: album.resume.as_ref().map(resume),
            section: match library::Section::of(album) {
                library::Section::Albums => Section::Albums,
                library::Section::Eps => Section::Eps,
                library::Section::Singles => Section::Singles,
                library::Section::Live => Section::Live,
                library::Section::Compilations => Section::Compilations,
                library::Section::Soundtracks => Section::Soundtracks,
                library::Section::Remixes => Section::Remixes,
                library::Section::Demos => Section::Demos,
                library::Section::Bootlegs => Section::Bootlegs,
                library::Section::Interviews => Section::Interviews,
                library::Section::AppearsOn => Section::AppearsOn,
            },
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Artist {
    pub id: String,
    pub name: String,
    /// Without the article: "Beatles". `letter` and the order of the lists follow it.
    pub sort_name: String,
    pub letter: String,
    pub genres: Vec<String>,
    pub album_count: u32,
    /// With one album only, Play Newest and Play Best say nothing.
    pub release_count: u32,
    pub song_count: u32,
    pub cover: Option<Cover>,
    pub accent: Option<Palette>,
    pub mean_rating: Option<f64>,
    pub play_count: u32,
    pub last_played_at: Option<u64>,
}

impl From<&Arc<api::Artist>> for Artist {
    fn from(artist: &Arc<api::Artist>) -> Self {
        Self {
            id: artist.id.clone(),
            name: artist.name.clone(),
            sort_name: artist.sort_name.clone(),
            letter: artist.letter.clone(),
            genres: artist.genres.clone(),
            album_count: number(artist.album_count),
            release_count: number(artist.release_count),
            song_count: number(artist.song_count),
            cover: artist.cover.as_ref().map(Into::into),
            accent: artist.accent.map(Into::into),
            mean_rating: artist.mean_rating,
            play_count: artist.play_count,
            last_played_at: artist.last_played_at.map(|time| time.0),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    pub song_count: u32,
    pub duration_ms: u64,
    pub cover: Option<Cover>,
    pub accent: Option<Palette>,
    pub owner_id: Option<String>,
    pub owner_name: Option<String>,
    /// Somebody else's: it can't be deleted.
    pub read_only: bool,
    /// For `delete_playlist`.
    pub version: u64,
    pub updated_at: Option<u64>,
    /// Without a cover: those of its first albums, 4 at most.
    pub mosaic: Vec<Cover>,
}

impl From<&api::Playlist> for Playlist {
    fn from(playlist: &api::Playlist) -> Self {
        Self {
            id: playlist.id.clone(),
            name: playlist.name.clone(),
            comment: playlist.comment.clone(),
            song_count: number(playlist.song_count),
            duration_ms: playlist.duration_ms,
            cover: playlist.cover.as_ref().map(Into::into),
            accent: playlist.accent.map(Into::into),
            owner_id: playlist.owner.as_ref().map(|owner| owner.id.clone()),
            owner_name: playlist.owner.as_ref().map(|owner| owner.name.clone()),
            read_only: playlist.read_only,
            version: playlist.version,
            updated_at: playlist.updated_at.map(|time| time.0),
            mosaic: all(playlist.mosaic.as_deref().unwrap_or_default()),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub album_id: Option<String>,
    pub album_name: String,
    pub artist_name: String,
    pub album_artist_name: String,
    pub credit: Vec<Credit>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub disc_subtitle: Option<String>,
    pub year: Option<i32>,
    pub duration_ms: u64,
    pub cover: Option<Cover>,
}

impl From<&Arc<api::Song>> for Song {
    fn from(song: &Arc<api::Song>) -> Self {
        Self {
            id: song.id.clone(),
            title: song.title.clone(),
            album_id: song.album_id.clone(),
            album_name: song.album_name.clone(),
            artist_name: song.artist_name.clone(),
            album_artist_name: song.album_artist_name.clone(),
            credit: credits(&song.credit),
            track: song.track,
            disc: song.disc,
            disc_subtitle: song.disc_subtitle.clone(),
            year: song.year,
            duration_ms: song.duration_ms,
            cover: song.cover.as_ref().map(Into::into),
        }
    }
}

pub fn all<'a, T: 'a, R: From<&'a T>>(items: &'a [T]) -> Vec<R> {
    items.iter().map(R::from).collect()
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct AlbumPage {
    pub album: Album,
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ArtistPage {
    pub artist: Artist,
    /// The oldest first, those the artist only appears on last.
    pub albums: Vec<Album>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct PlaylistPage {
    pub playlist: Playlist,
    pub songs: Vec<Song>,
}

/// The best match of every kind comes first.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Found {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Song>,
    /// How many there are of each kind.
    pub artists_total: u32,
    pub albums_total: u32,
    pub songs_total: u32,
    /// Enter opens the first of this kind. Only `search` says it.
    pub best: Option<FoundKind>,
}

impl From<library::Found> for Found {
    fn from(found: library::Found) -> Self {
        Self {
            artists: all(&found.artists),
            albums: all(&found.albums),
            songs: all(&found.songs),
            artists_total: number(found.total.artists),
            albums_total: number(found.total.albums),
            songs_total: number(found.total.songs),
            best: found.best.map(Into::into),
        }
    }
}

/// What a search is to find.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FoundKind {
    Artists,
    Albums,
    Songs,
}

impl From<FoundKind> for library::FoundKind {
    fn from(kind: FoundKind) -> Self {
        match kind {
            FoundKind::Artists => Self::Artists,
            FoundKind::Albums => Self::Albums,
            FoundKind::Songs => Self::Songs,
        }
    }
}

impl From<library::FoundKind> for FoundKind {
    fn from(kind: library::FoundKind) -> Self {
        match kind {
            library::FoundKind::Artists => Self::Artists,
            library::FoundKind::Albums => Self::Albums,
            library::FoundKind::Songs => Self::Songs,
        }
    }
}

/// What answers at the server's address, for About.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Software {
    pub name: String,
    pub version: String,
}

impl From<library::Software> for Software {
    fn from(software: library::Software) -> Self {
        Self { name: software.name, version: software.version }
    }
}

/// A DJ, in Segno's words.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub icon: String,
    pub album_count: u32,
}

impl From<&library::Station> for Station {
    fn from(station: &library::Station) -> Self {
        Self {
            id: station.id.clone(),
            name: station.name.clone(),
            summary: station.summary.clone(),
            description: station.description.clone(),
            icon: station.icon.clone(),
            album_count: number(station.album_count),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct EarlierQueue {
    pub id: String,
    pub title: String,
    pub song_count: u32,
    pub played_at: Option<u64>,
    /// The device that played it last, else the one that changed it last.
    pub played_by: Option<Writer>,
    /// It played to its end, and would start over. Otherwise it goes on in the one of `albums` with a `resume`.
    pub finished: bool,
    /// Those a row has room for, see `library::EarlierQueue::in_sight`.
    pub albums: Vec<QueuedAlbum>,
    /// Earlier ones are left out.
    pub cut_before: bool,
    /// The last of `albums` has no whole place.
    pub cut_after: bool,
    /// How many albums are not in `albums`, on either side.
    pub left_out_before: u32,
    pub left_out_after: u32,
}

/// How many whole covers a row in the menu of queues has room for.
const WHOLE: usize = 5;

#[derive(Debug, Clone, uniffi::Record)]
pub struct QueuedAlbum {
    pub title: String,
    pub artist_name: String,
    pub cover: Option<Cover>,
    pub song_count: u32,
    pub played: bool,
    /// The queue goes on in it, after this part of its songs.
    pub resume: Option<f64>,
}

impl From<&library::EarlierQueue> for EarlierQueue {
    fn from(queue: &library::EarlierQueue) -> Self {
        let sight = queue.in_sight(WHOLE);
        let album = |(at, album): (usize, &library::QueuedAlbum)| QueuedAlbum {
            title: album.title.clone(),
            artist_name: album.artist_name.clone(),
            cover: album.cover.as_ref().map(Into::into),
            song_count: number(album.song_count),
            played: queue.finished || at < queue.resume,
            resume: (!queue.finished && at == queue.resume)
                .then(|| f64::from(number(queue.done)) / f64::from(number(album.song_count.max(1)))),
        };
        Self {
            cut_before: sight.start > 0,
            cut_after: sight.len() > WHOLE,
            left_out_before: number(sight.start),
            left_out_after: number(queue.albums.len() - sight.end),
            albums: queue.albums.iter().enumerate().take(sight.end).skip(sight.start).map(album).collect(),
            id: queue.id.clone(),
            title: queue.title.clone(),
            song_count: number(queue.song_count),
            played_at: queue.played_at.map(|time| time.0),
            played_by: queue.played_by.as_ref().map(Into::into),
            finished: queue.finished,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum AlbumOrder {
    Added,
    Released,
    BestNew,
    Played,
    Title,
}

impl From<AlbumOrder> for library::AlbumOrder {
    fn from(order: AlbumOrder) -> Self {
        match order {
            AlbumOrder::Added => Self::Added,
            AlbumOrder::Released => Self::Released,
            AlbumOrder::BestNew => Self::BestNew,
            AlbumOrder::Played => Self::Played,
            AlbumOrder::Title => Self::Title,
        }
    }
}

#[derive(Debug, Clone, uniffi::Enum)]
pub enum Heading {
    Letter {
        letter: String,
    },
    /// Without a number Segno does not know the year.
    Year {
        year: Option<i32>,
    },
    Today,
    Yesterday,
    /// Since Monday.
    ThisWeek,
    /// The rest of this month. `number`: C# has no field with the name of a variant beside it.
    EarlierInMonth {
        number: u8,
    },
    /// An earlier month of this year.
    Month {
        number: u8,
    },
    UnknownDate,
}

impl From<library::Heading> for Heading {
    fn from(heading: library::Heading) -> Self {
        match heading {
            library::Heading::Letter(letter) => Self::Letter { letter },
            library::Heading::Year(year) => Self::Year { year },
            library::Heading::Today => Self::Today,
            library::Heading::Yesterday => Self::Yesterday,
            library::Heading::ThisWeek => Self::ThisWeek,
            library::Heading::EarlierInMonth(number) => Self::EarlierInMonth { number },
            library::Heading::Month(number) => Self::Month { number },
            library::Heading::UnknownDate => Self::UnknownDate,
        }
    }
}

/// An album and the heading it stands under. Equal neighbours share one.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SortedAlbum {
    pub album: Album,
    pub heading: Heading,
}

/// The beginning of the album list. `total` is of the whole list, unless Segno does not say it (recently played).
#[derive(Debug, Clone, uniffi::Record)]
pub struct AlbumsStart {
    pub albums: Vec<SortedAlbum>,
    pub total: Option<u32>,
}

/// The same of the artists.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ArtistsStart {
    pub artists: Vec<Artist>,
    pub total: Option<u32>,
}

pub fn sorted(
    albums: &[Arc<api::Album>],
    order: library::AlbumOrder,
    zone: &dyn crate::Zone,
) -> Vec<SortedAlbum> {
    let offset = |time: api::Time| zone.offset(time.0);
    let clock = library::LocalClock::now(&offset);
    let one = |album: &Arc<api::Album>| SortedAlbum {
        album: album.into(),
        heading: order.heading(album, &clock).into(),
    };
    albums.iter().map(one).collect()
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl From<Repeat> for api::Repeat {
    fn from(repeat: Repeat) -> Self {
        match repeat {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum QueueState {
    Playing,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Kind {
    Phone,
    Tablet,
    Laptop,
    Desktop,
    Car,
    Web,
    Other,
}

impl From<api::Kind> for Kind {
    fn from(kind: api::Kind) -> Self {
        match kind {
            api::Kind::Phone => Self::Phone,
            api::Kind::Tablet => Self::Tablet,
            api::Kind::Laptop => Self::Laptop,
            api::Kind::Desktop => Self::Desktop,
            api::Kind::Car => Self::Car,
            api::Kind::Web => Self::Web,
            api::Kind::Other => Self::Other,
        }
    }
}

/// The current song as the queue's view has it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Now {
    pub song_id: String,
    pub title: String,
    pub artist_name: String,
    pub artist_id: Option<String>,
    pub album_id: Option<String>,
    pub album_name: String,
    pub year: Option<i32>,
    pub cover: Option<Cover>,
    pub duration_ms: u64,
    pub album_rating: u8,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Queue {
    pub id: String,
    pub name: String,
    pub items: Vec<String>,
    /// Parallel to `items`.
    pub album_ids: Vec<Option<String>>,
    pub current_index: u32,
    pub state: QueueState,
    pub finished: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub station: Option<String>,
    pub playlist_id: Option<String>,
    pub now: Option<Now>,
    /// The device that plays it.
    pub holder_id: Option<String>,
}

impl Queue {
    fn from_view(queue: &api::Queue, holder_id: Option<String>) -> Self {
        let now = |now: &api::Now| Now {
            song_id: now.song_id.clone(),
            title: now.title.clone(),
            artist_name: now.artist_name.clone(),
            artist_id: now.artist_id.clone(),
            album_id: now.album_id.clone(),
            album_name: now.album_name.clone(),
            year: now.year,
            cover: now.cover.as_ref().map(Into::into),
            duration_ms: now.duration_ms,
            album_rating: now.album_rating,
        };
        Self {
            id: queue.id.clone(),
            name: queue.name.clone(),
            items: queue.items.clone(),
            album_ids: queue.album_ids.clone(),
            current_index: number(queue.current_index),
            state: match queue.state {
                api::QueueState::Playing => QueueState::Playing,
                api::QueueState::Paused => QueueState::Paused,
                api::QueueState::Stopped => QueueState::Stopped,
            },
            finished: queue.finished,
            shuffle: queue.shuffle,
            repeat: match queue.repeat {
                api::Repeat::Off => Repeat::Off,
                api::Repeat::All => Repeat::All,
                api::Repeat::One => Repeat::One,
            },
            station: queue.station.clone(),
            playlist_id: queue.playlist_id.clone(),
            now: queue.now.as_ref().map(now),
            holder_id,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub app_name: String,
    pub kind: Kind,
    pub online: bool,
    pub is_holder: bool,
    pub can_play: bool,
}

/// The device that played last.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LastPlayer {
    pub device_id: String,
    pub device_name: String,
    pub kind: Kind,
    pub online: bool,
    /// Segno lost it while it played; it may come back.
    pub dropped: bool,
}

/// A place in a song at one moment of `SegnoCore::steady_now`. While `running`, it moves on with that clock.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct Place {
    pub position_ms: u64,
    pub at: u64,
    pub running: bool,
    pub duration_ms: u64,
}

impl From<live::Anchor> for Place {
    fn from(anchor: live::Anchor) -> Self {
        Self {
            position_ms: anchor.position_ms,
            at: anchor.at.0,
            running: anchor.running,
            duration_ms: anchor.duration_ms,
        }
    }
}

/// What this computer plays. It is ahead of the queue's view.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum GainSource {
    Album,
    Song,
    /// Segno has none.
    None,
}

/// How much louder or quieter a song is played, after the limit its peak sets.
#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct Gain {
    pub db: f64,
    pub source: GainSource,
}

impl From<list::Gain> for Gain {
    fn from(gain: list::Gain) -> Self {
        let source = match gain.source {
            list::GainSource::Album => GainSource::Album,
            list::GainSource::Song => GainSource::Song,
            list::GainSource::None => GainSource::None,
        };
        Self { db: gain.db, source }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Here {
    /// Its row in the list that is shown with it. `None`: the song is not in that list, or another queue is shown.
    pub index: Option<u32>,
    pub song_id: String,
    pub place: Place,
    pub playing: bool,
    /// While it plays.
    pub gain: Option<Gain>,
}

impl From<holder::Here> for Here {
    fn from(here: holder::Here) -> Self {
        Self {
            index: here.index.map(number),
            song_id: here.song_id,
            place: here.place.into(),
            playing: here.playing,
            gain: here.gain.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Live {
    pub queue: Option<Queue>,
    pub devices: Vec<Device>,
    /// The device Play goes to. Without one it is whoever presses it.
    pub play_target_id: Option<String>,
    pub last_player: Option<LastPlayer>,
    /// The DJ that goes on after the last song.
    pub next_station: Option<String>,
    pub place: Option<Place>,
    pub here: Option<Here>,
    /// Also when another device plays it. Lists of played albums leave it out.
    pub now_playing_album_id: Option<String>,
    /// At the end of the queue Segno would refuse Next.
    pub can_go_next: bool,
    /// Previous and the seek bar. A queue that ran to its end has neither.
    pub can_go_back: bool,
    /// The device that the music is on its way to, from the press until Segno says how it went.
    pub moving_to_id: Option<String>,
    /// The other device that Segno lost while it played (REQ-CON-09).
    pub lost: Option<LastPlayer>,
}

impl Live {
    pub fn new(
        view: &api::LiveView,
        place: Option<live::Anchor>,
        here: Option<holder::Here>,
        facts: Facts,
    ) -> Self {
        let device = |device: &api::Device| Device {
            id: device.device_id.clone(),
            name: device.device_name.clone(),
            app_name: device.app_name.clone(),
            kind: device.kind.into(),
            online: device.online,
            is_holder: device.is_holder,
            can_play: device.can_play,
        };
        let last = |last: &api::LastPlayer| LastPlayer {
            device_id: last.device_id.clone(),
            device_name: last.device_name.clone(),
            kind: last.kind.into(),
            online: last.online,
            dropped: last.state == api::LastPlayerState::Dropped,
        };
        let holder_id = view.holder_id().map(str::to_owned);
        Self {
            queue: view.queue.as_ref().map(|q| Queue::from_view(q, holder_id)),
            devices: view.devices.iter().map(device).collect(),
            play_target_id: view.play_target.as_ref().and_then(|target| target.device_id.clone()),
            last_player: view.last_player.as_ref().map(last),
            next_station: view.end_of_queue.as_ref().map(|next| next.station_id.clone()),
            place: place.map(Into::into),
            here: here.map(Into::into),
            now_playing_album_id: view.now_playing_album_id.clone(),
            can_go_next: facts.can_go_next,
            can_go_back: facts.can_go_back,
            moving_to_id: facts.moving_to,
            lost: facts.lost.as_ref().map(last),
        }
    }
}
