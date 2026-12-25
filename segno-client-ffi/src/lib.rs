//! The border of `segno-client` for C# and Swift (architecture §8): plain data, no rules of its own.
#![allow(unsafe_code)]

mod log;
mod presses;
mod records;

use std::{
    future::Future,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use segno_client::{
    api, blocks,
    client::{self, Client},
    clock::SystemClock,
    device::{self, DeviceKind},
    http::Http,
    library,
    machine::link,
    player::Player,
    secret::Secret,
    session,
};
use segno_player_mpv::{MpvPlayer, Output};

use presses::{Notice, Outcome, Press};
use records::{
    Album, AlbumOrder, AlbumPage, AlbumsStart, ArtistPage, ArtistsStart, Colour, Cover, EarlierQueue, Found,
    FoundKind, Live, Playlist, PlaylistPage, Showing, Software, Song, SortedAlbum, Station, all, number,
    sorted,
};

uniffi::setup_scaffolding!();

/// This computer and app, as Segno sees them (§7.9.17).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ThisDevice {
    pub install_id: String,
    pub name: String,
    pub platform: String,
    pub model: Option<String>,
    pub app: String,
    pub app_name: String,
    pub app_version: String,
    pub laptop: bool,
}

impl From<ThisDevice> for device::Device {
    fn from(device: ThisDevice) -> Self {
        Self {
            install_id: device.install_id,
            name: device.name,
            platform: device.platform,
            model: device.model,
            app: device.app,
            app_name: device.app_name,
            app_version: device.app_version,
            kind: if device.laptop { DeviceKind::Laptop } else { DeviceKind::Desktop },
            player: true,
        }
    }
}

/// The token belongs into the password store, the rest into the settings.
#[derive(Clone, uniffi::Record)]
pub struct Session {
    pub address: String,
    pub token: String,
    pub server_id: String,
    pub server_name: String,
    pub user_id: String,
    pub user_name: String,
    pub device_id: String,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SignInError {
    #[error("not a server address")]
    Address,
    #[error("wrong user name or password")]
    Credentials,
    #[error("too many attempts")]
    TooManyAttempts,
    #[error("no Segno at this address")]
    NotSegno,
    #[error("the app is too old for this Segno")]
    AppTooOld,
    #[error("this Segno is too old for the app")]
    ServerTooOld,
    #[error("no answer")]
    NoAnswer,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ReadError {
    #[error("Segno did not answer")]
    NoAnswer,
    #[error("gone from the library")]
    Gone,
    #[error("Segno refused or answered something else")]
    Failed,
}

impl From<library::ReadError> for ReadError {
    fn from(error: library::ReadError) -> Self {
        match error {
            library::ReadError::NoAnswer => Self::NoAnswer,
            library::ReadError::Gone => Self::Gone,
            library::ReadError::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum StartError {
    #[error("not a server address")]
    Address,
    #[error("the core could not be started")]
    Failed,
}

/// The address in the form the core uses, or nothing when it is none.
#[uniffi::export]
pub fn plain_address(address: String, device: ThisDevice) -> Option<String> {
    Http::new(&address, &device.into()).ok().map(|http| http.address().into())
}

#[uniffi::export]
pub async fn sign_in(
    address: String,
    user: String,
    password: String,
    device: ThisDevice,
) -> Result<Session, SignInError> {
    let (password, device) = (Secret::new(password), device.into());
    let work = async move { session::sign_in(&address, &user, &password, &device).await };
    match session::apart(work).await {
        Some(Ok(session)) => Ok(Session {
            address: session.address,
            token: session.token.reveal().into(),
            server_id: session.server_id,
            server_name: session.server_name,
            user_id: session.user_id,
            user_name: session.user_name,
            device_id: session.device_id,
        }),
        Some(Err(session::SignInError::Address)) => Err(SignInError::Address),
        Some(Err(session::SignInError::Credentials)) => Err(SignInError::Credentials),
        Some(Err(session::SignInError::TooManyAttempts)) => Err(SignInError::TooManyAttempts),
        Some(Err(session::SignInError::NotSegno)) => Err(SignInError::NotSegno),
        Some(Err(session::SignInError::AppTooOld)) => Err(SignInError::AppTooOld),
        Some(Err(session::SignInError::ServerTooOld)) => Err(SignInError::ServerTooOld),
        Some(Err(session::SignInError::Failed(error))) => {
            tracing::warn!(%error, "signing in");
            Err(SignInError::NoAnswer)
        }
        None => Err(SignInError::NoAnswer),
    }
}

/// Revokes the token. `false`: Segno did not answer, so it may still be valid there.
#[uniffi::export]
pub async fn sign_out(address: String, token: String, device: ThisDevice) -> bool {
    let Ok(http) = Http::new(&address, &device.into()) else { return false };
    let http = http.with_token(Secret::new(token));
    let answer = session::apart(async move { session::sign_out(&http).await }).await;
    answer == Some(session::SignedOut::Revoked)
}

/// Writes the core's log into `folder`, and what `write_log` is given.
#[uniffi::export]
pub fn start_log(folder: String) {
    log::start(&PathBuf::from(folder));
}

#[uniffi::export]
pub fn write_log(line: String) {
    tracing::info!(target: "app", "{line}");
}

/// A part of the queue as it is shown (REQ-QUE-02).
#[derive(Debug, Clone, uniffi::Record)]
pub struct Part {
    pub is_album: bool,
    pub start: u32,
    pub count: u32,
}

/// Of the libmpv that plays here, for the About window: "0.41.0".
#[uniffi::export]
pub fn libmpv_version() -> Option<String> {
    segno_player_mpv::libmpv_version()
}

#[uniffi::export]
pub fn queue_parts(album_ids: Vec<Option<String>>) -> Vec<Part> {
    let part = |part| match part {
        blocks::Part::Album(items) => {
            Part { is_album: true, start: number(items.start), count: number(items.len()) }
        }
        blocks::Part::Song(at) => Part { is_album: false, start: number(at), count: 1 },
    };
    blocks::parts(&album_ids).into_iter().map(part).collect()
}

/// The choices of Play On, in the order they are shown (REQ-CON-08). `own_device` is this computer.
#[uniffi::export]
pub fn play_on(devices: Vec<records::Device>, own_device: String) -> Vec<records::Device> {
    api::players(devices, &own_device, |device| (&device.id, device.online && device.can_play))
}

/// Whether this app and Segno fit together. When Segno does not say, they do.
#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Versions {
    Fit,
    AppTooOld,
    ServerTooOld,
}

impl From<library::Versions> for Versions {
    fn from(versions: library::Versions) -> Self {
        match versions {
            library::Versions::Fit => Self::Fit,
            library::Versions::AppTooOld => Self::AppTooOld,
            library::Versions::ServerTooOld => Self::ServerTooOld,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum Connection {
    Connecting,
    Online,
    Reconnecting,
    /// Never online since the start.
    NoAnswer,
    ServerError,
    /// Never online since the start, because the versions do not fit. `Versions` came before and says which is too old.
    WrongVersion,
    SignedOut,
}

impl From<link::Connection> for Connection {
    fn from(connection: link::Connection) -> Self {
        match connection {
            link::Connection::Connecting => Self::Connecting,
            link::Connection::Online => Self::Online,
            link::Connection::Reconnecting => Self::Reconnecting,
            link::Connection::Unreachable(link::Why::NoAnswer) => Self::NoAnswer,
            link::Connection::Unreachable(link::Why::ServerError) => Self::ServerError,
            link::Connection::Unreachable(link::Why::WrongVersion) => Self::WrongVersion,
            link::Connection::SignedOut => Self::SignedOut,
        }
    }
}

// Each one is handed over at once, and a binding cannot carry a box.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Update {
    Connection {
        connection: Connection,
    },
    Live {
        live: Live,
    },
    Notice {
        notice: Notice,
    },
    /// What became of the press with this number. Each gets exactly one as long as the core runs, after the `Live` or the
    /// `Notice` that belongs to it. The app then drops its own picture of the press and shows the live view.
    Pressed {
        id: u64,
        outcome: Outcome,
    },
    /// It comes when that changes; until the first one they fit.
    Versions {
        versions: Versions,
    },
    ReadPageAgain,
    /// The songs of the live queue, and the ids of those that are gone from the library. The list may be a newer one
    /// already: a song that is in neither has not been read yet, and comes with the next of these.
    Songs {
        songs: Vec<Song>,
        missing: Vec<String>,
    },
    /// The user's queues, the last one played first. It comes after the start and after every change, so that a menu
    /// can show the last one at once.
    Queues {
        queues: Vec<EarlierQueue>,
    },
    Colour {
        colour: Colour,
    },
    Rated {
        album_id: String,
        rating: u8,
    },
    Volume {
        level: f64,
        muted: bool,
    },
}

impl From<client::Update> for Update {
    fn from(update: client::Update) -> Self {
        match update {
            client::Update::Connection(connection) => Self::Connection { connection: connection.into() },
            client::Update::Live { view, place, here, facts } => {
                Self::Live { live: Live::new(&view, place, here, facts) }
            }
            client::Update::Notice(notice) => Self::Notice { notice: notice.into() },
            client::Update::Pressed { id, outcome } => Self::Pressed { id: id.0, outcome: outcome.into() },
            client::Update::Versions(versions) => Self::Versions { versions: versions.into() },
            client::Update::ReadPageAgain => Self::ReadPageAgain,
            client::Update::Songs { songs, missing } => {
                Self::Songs { songs: songs.values().map(Into::into).collect(), missing: missing.to_vec() }
            }
            client::Update::Queues(queues) => {
                Self::Queues { queues: queues.iter().map(Into::into).collect() }
            }
            client::Update::Colour(colour) => Self::Colour { colour: colour.into() },
            client::Update::Rated { album_id, rating } => Self::Rated { album_id, rating },
            client::Update::Volume { level, muted } => Self::Volume { level, muted },
        }
    }
}

/// Gets the core's updates, in order, on a thread of their own.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    fn update(&self, update: Update);
}

/// The user's time zone.
#[uniffi::export(with_foreign)]
pub trait Zone: Send + Sync {
    /// The seconds it is ahead of UTC at this moment, in milliseconds since 1970.
    fn offset(&self, at: u64) -> i32;
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Account {
    pub address: String,
    pub server_id: String,
    pub user_id: String,
    /// For what has to last.
    pub folder: String,
    /// For what can be read again.
    pub cache: String,
}

/// The running core. It ends with `quit`.
#[derive(uniffi::Object)]
pub struct SegnoCore {
    client: Client,
    /// The app quits and wants to hear nothing more.
    quits: Arc<AtomicBool>,
}

fn index(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn millis(ms: u32) -> Duration {
    Duration::from_millis(ms.into())
}

#[uniffi::export]
impl SegnoCore {
    /// `silent` plays in real time without sound, for tests.
    #[uniffi::constructor]
    pub fn start(
        account: Account,
        token: String,
        device: ThisDevice,
        silent: bool,
        listener: Arc<dyn Listener>,
    ) -> Result<Self, StartError> {
        let app = device.app_name.clone();
        let http = Http::new(&account.address, &device.into()).map_err(|_| StartError::Address)?;
        let place = client::Account {
            folder: account.folder.into(),
            cache: account.cache.into(),
            server_id: account.server_id,
            user_id: account.user_id,
        };
        let http = http.with_token(Secret::new(token));
        let started = Client::start(http, place, Arc::new(SystemClock::default()), |tell| {
            let output = if silent { Output::Silent } else { Output::Desktop };
            match MpvPlayer::start(&app, &output, tell) {
                Ok(player) => Some(Box::new(player) as Box<dyn Player>),
                Err(error) => {
                    tracing::error!(%error, "the player");
                    None
                }
            }
        });
        let failed = |error: std::io::Error| {
            tracing::error!(%error, "the core");
            StartError::Failed
        };
        let (client, mut updates) = started.map_err(failed)?;
        let runtime = tokio::runtime::Builder::new_current_thread().build().map_err(failed)?;
        let quits = Arc::new(AtomicBool::new(false));
        let is_over = quits.clone();
        let listen = move || {
            runtime.block_on(async {
                while let Some(update) = updates.next().await
                    && !is_over.load(Ordering::SeqCst)
                {
                    listener.update(update.into());
                }
            });
        };
        thread::Builder::new().name("segno-updates".into()).spawn(listen).map_err(failed)?;
        Ok(Self { client, quits })
    }

    /// Its number, which is never 0. `Update::Pressed` says what became of it. Call this on the thread that takes the
    /// updates: on another one that update can be there before the app knows the number.
    pub fn press(&self, press: Press) -> u64 {
        self.client.press(press.into()).0
    }

    /// The page in front has changed. That is all a page does about colour.
    pub fn showing(&self, showing: Showing) {
        self.client.showing(showing.into());
    }

    /// Sets the stars of an album, or clears them with 0. `was` is what the user saw.
    pub fn rate(&self, album_id: String, rating: u8, was: u8) {
        self.client.rate(&album_id, rating, was);
    }

    /// Try Again.
    pub fn connect(&self) {
        self.client.connect();
    }

    /// The volume of this computer, from 0 to 1.
    pub fn volume(&self, level: f64, muted: bool) {
        self.client.volume(level, muted);
    }

    /// The network came back, or the computer woke.
    pub fn woke(&self) {
        self.client.woke();
    }

    /// The clock of `Place::at`.
    pub fn steady_now(&self) -> u64 {
        self.client.steady_now().0
    }

    /// Pauses what plays here before the computer sleeps. Blocks until Segno knows, `longest_ms` at most.
    pub fn sleep(&self, longest_ms: u32) -> bool {
        self.client.sleep(millis(longest_ms))
    }

    /// Ends the core. Blocks until it has ended, `longest_ms` at most. No update begins to arrive any more.
    pub fn quit(&self, longest_ms: u32) -> bool {
        self.quits.store(true, Ordering::SeqCst);
        self.client.quit(millis(longest_ms))
    }

    /// The beginning of `albums`, for a page that shows nothing yet. The whole list then takes its place.
    pub async fn albums_start(
        &self,
        order: AlbumOrder,
        zone: Arc<dyn Zone>,
    ) -> Result<AlbumsStart, ReadError> {
        let order = order.into();
        let start = self.client.library().albums_start(order).await?;
        Ok(AlbumsStart { albums: sorted(&start.items, order, &*zone), total: start.total.map(number) })
    }

    pub async fn albums(
        &self,
        order: AlbumOrder,
        zone: Arc<dyn Zone>,
    ) -> Result<Vec<SortedAlbum>, ReadError> {
        let order = order.into();
        let albums = self.client.library().albums(order).await?;
        Ok(sorted(&albums, order, &*zone))
    }

    pub async fn first_albums(&self, order: AlbumOrder, count: u32) -> Result<Vec<Album>, ReadError> {
        Ok(all(&self.client.library().first_albums(order.into(), index(count)).await?))
    }

    /// The beginning of `artists`, as `albums_start`.
    pub async fn artists_start(&self) -> Result<ArtistsStart, ReadError> {
        let start = self.client.library().artists_start().await?;
        Ok(ArtistsStart { artists: all(&start.items), total: start.total.map(number) })
    }

    pub async fn artists(&self) -> Result<Vec<records::Artist>, ReadError> {
        Ok(all(&self.client.library().artists().await?))
    }

    /// The artists of the albums started last.
    pub async fn recent_artists(&self, count: u32) -> Result<Vec<records::Artist>, ReadError> {
        Ok(all(&self.client.library().recent_artists(index(count)).await?))
    }

    /// The queues of `Update::Queues`, and those without songs.
    pub async fn all_queues(&self) -> Result<Vec<EarlierQueue>, ReadError> {
        Ok(self.client.library().all_queues().await?.iter().map(|queue| (&**queue).into()).collect())
    }

    /// Segno's name and version.
    pub async fn server_software(&self) -> Result<Software, ReadError> {
        Ok(self.client.library().software().await?.into())
    }

    pub async fn playlists(&self) -> Result<Vec<Playlist>, ReadError> {
        Ok(self.client.library().playlists().await?.iter().map(|playlist| (&**playlist).into()).collect())
    }

    pub async fn album(&self, id: String) -> Result<AlbumPage, ReadError> {
        let page = self.client.library().album(&id).await?;
        Ok(AlbumPage { album: (&page.album).into(), songs: all(&page.songs) })
    }

    pub async fn artist(&self, id: String) -> Result<ArtistPage, ReadError> {
        let page = self.client.library().artist(&id).await?;
        Ok(ArtistPage { artist: (&page.artist).into(), albums: all(&page.albums) })
    }

    pub async fn playlist(&self, id: String) -> Result<PlaylistPage, ReadError> {
        let page = self.client.library().playlist(&id).await?;
        Ok(PlaylistPage { playlist: (&*page.playlist).into(), songs: all(&page.songs) })
    }

    pub async fn search(&self, text: String) -> Result<Found, ReadError> {
        Ok(self.client.library().search(&text).await?.into())
    }

    /// More of one kind, from the one at `offset` on, 100 at most. The other kinds stay empty.
    pub async fn search_more(
        &self,
        text: String,
        kind: FoundKind,
        offset: u32,
        count: u32,
    ) -> Result<Found, ReadError> {
        let library = self.client.library();
        Ok(library.search_more(&text, kind.into(), index(offset), index(count)).await?.into())
    }

    pub async fn stations(&self) -> Result<Vec<Station>, ReadError> {
        Ok(all(&self.client.library().stations().await?))
    }

    pub async fn undo_dislike(&self, station: String, album_id: String) -> Result<(), ReadError> {
        read(self.client.library().undo_dislike(&station, &album_id)).await
    }

    /// Makes a playlist of the live queue.
    pub async fn save_queue(&self, name: String, queue_id: String) -> Result<Playlist, ReadError> {
        Ok((&self.client.library().save_queue(&name, &queue_id).await?).into())
    }

    /// Deletes a playlist for good. `false`: it is another version by now, so nothing was deleted.
    pub async fn delete_playlist(&self, id: String, version: u64) -> Result<bool, ReadError> {
        read(self.client.library().delete_playlist(&id, version)).await
    }

    /// The file of a cover that is `pixels` wide on the screen. With `again` a new copy of a damaged one.
    pub async fn cover(&self, cover: Cover, pixels: u32, again: bool) -> Result<String, ReadError> {
        let (cover, library) = (cover.into(), self.client.library());
        let reading = if again { library.cover_again(&cover, pixels) } else { library.cover(&cover, pixels) };
        Ok(reading.await?.to_string_lossy().into_owned())
    }
}

async fn read<T>(reading: impl Future<Output = Result<T, library::ReadError>>) -> Result<T, ReadError> {
    Ok(reading.await?)
}
