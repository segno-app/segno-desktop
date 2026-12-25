//! Against a real Segno on a test server, started by `scripts/check-live`. Never against one in daily use.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{cell::RefCell, sync::Arc, time::Duration};

use segno_client::{
    api::{Album, LiveView, Repeat},
    client::{Account, Client, Update, Updates},
    clock::SystemClock,
    colour::Showing,
    device::{Device, DeviceKind},
    http::{Code, Http},
    library::{AlbumOrder, FoundKind, ReadError},
    machine::{
        edit::{Edit, Place, Songs},
        lane::{ArtistOrder, Load, Notice, Press},
        link::Connection,
    },
    secret::Secret,
    session::{SignInError, SignedOut, sign_in, sign_out},
};

fn variable(name: &str) -> String {
    std::env::var(name).unwrap()
}

/// A remote: Segno never asks it to play.
fn account() -> Account {
    let folder = std::env::temp_dir().join("segno-tests");
    Account { cache: folder.join("cache"), folder, server_id: "test".into(), user_id: "test".into() }
}

fn device() -> Device {
    Device {
        install_id: "segno-desktop-live-test".into(),
        name: "Segno desktop tests".into(),
        platform: "linux".into(),
        model: None,
        app: "segno-linux".into(),
        app_name: "Segno for Linux".into(),
        app_version: "0.1.0".into(),
        kind: DeviceKind::Desktop,
        player: false,
    }
}

async fn signed_in() -> Http {
    let password = Secret::new(variable("SEGNO_PASSWORD"));
    let session =
        sign_in(&variable("SEGNO_ADDRESS"), &variable("SEGNO_USER"), &password, &device()).await.unwrap();
    Http::new(&session.address, &device()).unwrap().with_token(session.token)
}

#[tokio::test]
#[ignore = "needs a test server"]
async fn sign_in_and_out() {
    let (address, user) = (variable("SEGNO_ADDRESS"), variable("SEGNO_USER"));
    let wrong = sign_in(&address, &user, &Secret::new("wrong"), &device()).await;
    assert_eq!(wrong, Err(SignInError::Credentials));

    let http = signed_in().await;
    let me: serde_json::Value = http.get("me").await.unwrap();
    assert_eq!(me["device"]["name"], "Segno desktop tests");
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
    assert!(http.get::<serde_json::Value>("me").await.is_err(), "the token is gone");
}

/// Presses, and waits until the live view is as wanted. Gives the notices that came meanwhile.
async fn press(
    client: &Client,
    updates: &mut Updates,
    press: Press,
    wanted: impl Fn(&LiveView) -> bool,
) -> Vec<Notice> {
    let shown = format!("{press:?}");
    client.press(press);
    let mut notices = Vec::new();
    let wait = async {
        loop {
            match updates.next().await.unwrap() {
                Update::Live { view, .. } if wanted(&view) => return,
                Update::Notice(notice) => notices.push(notice),
                _ => {}
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(5), wait).await.is_err() {
        panic!("{shown}: not as wanted, notices {notices:?}");
    }
    notices
}

async fn notice(client: &Client, updates: &mut Updates, press: Press) -> Notice {
    client.press(press);
    next_notice(updates).await
}

async fn next_notice(updates: &mut Updates) -> Notice {
    let wait = async {
        loop {
            if let Update::Notice(notice) = updates.next().await.unwrap() {
                return notice;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait).await.unwrap()
}

/// Every kind of press as a remote, while nobody plays: Segno carries them out itself.
#[tokio::test]
#[ignore = "needs a test server"]
async fn a_remote_without_a_player() {
    let http = signed_in().await;
    let (client, mut updates) =
        Client::start(http.clone(), account(), Arc::new(SystemClock::default()), |_| None).unwrap();
    assert!(matches!(updates.next().await.unwrap(), Update::Volume { .. }));
    assert!(matches!(updates.next().await.unwrap(), Update::Connection(Connection::Online)));
    let Update::Live { view, .. } = updates.next().await.unwrap() else { panic!("no live view") };
    let busy = |view: &LiveView| view.devices.iter().any(|device| device.online && device.can_play);
    if busy(&view) {
        // Segno notices only after a while that the player of the last run is gone.
        let gone = async {
            while !matches!(updates.next().await.unwrap(), Update::Live { view, .. } if !busy(&view)) {}
        };
        let gone = tokio::time::timeout(Duration::from_secs(60), gone).await;
        assert!(gone.is_ok(), "another test plays with this account right now");
    }

    let albums: serde_json::Value = http.get("albums?limit=50").await.unwrap();
    let mut albums = albums["items"].as_array().unwrap().iter();
    let album = albums.find(|album| album["songCount"].as_u64() >= Some(4)).unwrap();
    let id = |key: &str| album[key].as_str().unwrap().to_owned();

    let (c, u) = (&client, &mut updates);
    let index = |view: &LiveView| view.queue.as_ref().map(|queue| queue.current_index);
    let nobody = [Notice::Refused(Code::NoPlayer)];
    let load = Press::Load { what: Load::Album(id("id")), index: 1, position_ms: 0 };
    // The queue is live, and nobody plays it (§7.9.7). The view and the refusal come in any order.
    let refused = press(c, u, load, |view| index(view) == Some(1)).await;
    if refused.is_empty() {
        assert!(matches!(next_notice(u).await, Notice::Refused(Code::NoPlayer)));
    } else {
        assert_eq!(refused, nobody);
    }
    assert_eq!(notice(c, u, Press::Play).await, nobody[0]);
    press(c, u, Press::Next, |view| index(view) == Some(2)).await;
    press(c, u, Press::Previous, |view| index(view) == Some(1)).await;
    let ms = 7_000;
    press(c, u, Press::Seek { position_ms: ms }, |view| view.queue.as_ref().unwrap().position_ms == ms).await;
    // Segno takes up the album's queue of the last run again, with its modes.
    let as_left: LiveView = http.get("live").await.unwrap();
    if as_left.queue.unwrap().repeat == Repeat::All {
        press(c, u, Press::Repeat(Repeat::Off), |view| view.queue.as_ref().unwrap().repeat == Repeat::Off)
            .await;
    }
    press(c, u, Press::Repeat(Repeat::All), |view| view.queue.as_ref().unwrap().repeat == Repeat::All).await;
    press(c, u, Press::Shuffle(true), |view| view.queue.as_ref().unwrap().shuffle).await;
    press(c, u, Press::Shuffle(false), |view| !view.queue.as_ref().unwrap().shuffle).await;

    let http_view: LiveView = http.get("live").await.unwrap();
    let queue = http_view.queue.unwrap();
    let jump = Press::Jump { index: 3, song_id: queue.items[3].clone() };
    assert_eq!(notice(c, u, jump).await, nobody[0], "a picked song is to play");
    let live: LiveView = http.get("live").await.unwrap();
    assert_eq!(index(&live), Some(3));
    let wrong = Press::Jump { index: 0, song_id: queue.items[1].clone() };
    assert_eq!(notice(c, u, wrong).await, Notice::QueueChanged);
    let past_end = Press::Jump { index: queue.items.len(), song_id: queue.items[1].clone() };
    assert_eq!(notice(c, u, past_end).await, Notice::QueueChanged);
    assert_eq!(notice(c, u, Press::SkipAlbum).await, Notice::Refused(Code::NotStation));
    assert_eq!(notice(c, u, Press::Dislike { album_id: None }).await, Notice::Refused(Code::NotStation));
    let nowhere = Press::Transfer { device_id: "no-such-device".into() };
    assert_eq!(notice(c, u, nowhere).await, Notice::Refused(Code::InvalidRequest));

    // Edits, with two songs of the same album as the new ones.
    let old = queue.items.clone();
    let items = |view: &LiveView| view.queue.as_ref().unwrap().items.clone();
    let two = || Songs::Ids(old[..2].to_vec());
    let edit = |edit| Press::Edit(edit);
    let long = old.len() + 2;
    press(c, u, edit(Edit::Append(two())), |view| {
        items(view).ends_with(&old[..2]) && items(view).len() == long
    })
    .await;
    let remove = Edit::Remove { indices: vec![long - 2, long - 1], song_ids: old[..2].to_vec() };
    press(c, u, edit(remove), |view| items(view) == old).await;
    // The queue has become shorter meanwhile, and these songs are not in it any more.
    let gone = Edit::Remove { indices: vec![long - 2, long - 1], song_ids: vec!["so_gone".into(); 2] };
    assert_eq!(notice(c, u, edit(gone)).await, Notice::QueueChanged);
    press(c, u, edit(Edit::PlayNext(two())), |view| items(view)[4..6] == old[..2]).await;
    let remove = Edit::Remove { indices: vec![4, 5], song_ids: old[..2].to_vec() };
    press(c, u, edit(remove), |view| items(view) == old).await;
    // Meant for a list that had one song more in front: it still lands before the same song.
    let mut other = old.clone();
    other.insert(0, "so_gone".into());
    let insert = Edit::Insert { songs: two(), place: Place::new(&other, 2) };
    press(c, u, edit(insert), |view| items(view)[1..3] == old[..2]).await;
    let to_front = Edit::Move { indices: vec![1, 2], song_ids: old[..2].to_vec(), to: 0 };
    press(c, u, edit(to_front), |view| items(view)[..3] == [&old[..2], &old[..1]].concat()).await;
    // One after the other without waiting: the numbers are all from the list on screen (REQ-CON-10).
    let long = old.len() + 2;
    c.press(edit(Edit::Remove { indices: vec![0, 1], song_ids: old[..2].to_vec() }));
    c.press(edit(Edit::Remove { indices: vec![long - 1], song_ids: vec![old[old.len() - 1].clone()] }));
    let last = Songs::Ids(vec![old[old.len() - 1].clone()]);
    press(c, u, edit(Edit::Append(last)), |view| items(view) == old).await;
    press(c, u, edit(Edit::PlayNext(two())), |view| items(view).len() == long).await;
    let wrong = Edit::Move { indices: vec![0], song_ids: vec!["so_gone".into()], to: 1 };
    assert_eq!(notice(c, u, edit(wrong)).await, Notice::QueueChanged);

    // A song from elsewhere is read by its id (§5.2). It leaves again, because Segno keeps this queue for the next run.
    let now: LiveView = http.get("live").await.unwrap();
    let there = items(&now);
    // The songs of the queue that was live at the start are known already.
    let known =
        [there.clone(), view.queue.as_ref().map(|queue| queue.items.clone()).unwrap_or_default()].concat();
    let mut new = None;
    for album in albums {
        let path = format!("albums/{}?include=songs", album["id"].as_str().unwrap());
        let page: serde_json::Value = http.get(&path).await.unwrap();
        let id = page["songs"][0]["id"].as_str().unwrap().to_owned();
        if !known.contains(&id) {
            new = Some(id);
            break;
        }
    }
    let new = new.unwrap();
    let read: serde_json::Value = http.get(&format!("songs?ids=so_nothing,{new}")).await.unwrap();
    assert_eq!(read["items"].as_array().unwrap().len(), 1);
    c.press(edit(Edit::Append(Songs::Ids(vec![new.clone()]))));
    let is_shown =
        |update| matches!(update, Update::Songs { songs, .. } if songs.contains_key(&new)).then_some(());
    wait(u, is_shown).await;
    let remove = Edit::Remove { indices: vec![there.len()], song_ids: vec![new.clone()] };
    press(c, u, edit(remove), |view| items(view) == there).await;

    let songs = Load::Songs { ids: queue.items[..2].to_vec(), name: Some("Segno test".into()) };
    let named = |view: &LiveView, name: &str| view.queue.as_ref().is_some_and(|queue| queue.name == name);
    press(c, u, Press::Load { what: songs, index: 0, position_ms: 0 }, |view| named(view, "Segno test"))
        .await;
    let back = Press::Switch { queue_id: queue.id.clone(), index: Some(0), here: false };
    press(c, u, back, |view| view.queue.as_ref().unwrap().id == queue.id && index(view) == Some(0)).await;
    let order = ArtistOrder::Discography;
    let artist = album["artistId"].as_str().or(album["artists"][0]["id"].as_str()).unwrap().to_owned();
    let artist = Load::Artist { id: artist, order, shuffle: false };
    press(c, u, Press::Load { what: artist, index: 0, position_ms: 0 }, |view| {
        view.queue.as_ref().unwrap().id != queue.id
    })
    .await;
    press(c, u, Press::New, |view| view.queue.as_ref().unwrap().items.is_empty()).await;
    assert_eq!(notice(c, u, Press::Play).await, Notice::Refused(Code::EmptyQueue));

    assert!(client.quit(Duration::from_secs(2)));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
}

/// Waits for an update that `pick` takes.
async fn wait<T>(updates: &mut Updates, pick: impl Fn(Update) -> Option<T>) -> T {
    let wait = async {
        loop {
            if let Some(found) = pick(updates.next().await.unwrap()) {
                return found;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait).await.unwrap()
}

/// What pages read, the colour and the stars.
#[tokio::test]
#[ignore = "needs a test server"]
async fn the_library() {
    let http = signed_in().await;
    let start =
        || Client::start(http.clone(), account(), Arc::new(SystemClock::default()), |_| None).unwrap();
    let (client, mut updates) = start();
    let library = client.library().clone();
    // The cover of the playing album, once its colour is told.
    let playing = RefCell::new(None);
    let has_queues = |update| match update {
        Update::Colour(colour) => {
            playing.replace(colour.cover);
            None
        }
        update => matches!(update, Update::Queues(queues) if !queues.is_empty()).then_some(()),
    };
    wait(&mut updates, has_queues).await;
    let by_title = library.albums(AlbumOrder::Title).await.unwrap();
    assert!(by_title.len() > 20 && by_title.is_sorted_by_key(|album| album.letter.clone()));
    assert_eq!(library.albums(AlbumOrder::Title).await.unwrap(), by_title, "now from memory");
    let beginning = library.albums_start(AlbumOrder::Title).await.unwrap();
    assert_eq!(
        (&beginning.items[..], beginning.total),
        (&by_title[..beginning.items.len()], Some(by_title.len()))
    );
    assert_eq!(library.albums(AlbumOrder::Added).await.unwrap().len(), by_title.len());
    let played = library.albums(AlbumOrder::Played).await.unwrap();
    let shelf = library.first_albums(AlbumOrder::Played, 3).await.unwrap();
    // Each account has its own plays, and a new one none.
    assert_eq!(shelf[..], played[..played.len().min(3)]);
    assert!(library.albums(AlbumOrder::BestNew).await.unwrap().iter().all(|album| album.user_rating >= 4));

    // Not the playing one: its colour is not told again.
    let is_other = |album: &&Arc<Album>| album.cover.is_some() && album.cover != *playing.borrow();
    let album = by_title.iter().filter(is_other).find(|album| album.accent.is_some()).unwrap();
    let page = library.album(&album.id).await.unwrap();
    assert_eq!(page.songs.len(), album.song_count);
    assert!(
        page.songs.iter().all(|song| song.album_id.as_ref() == Some(&album.id) && !song.title.is_empty())
    );
    let artist = album.credit[0].artist_id.as_ref().unwrap();
    let artist = library.artist(artist).await.unwrap();
    assert!(artist.albums.iter().any(|other| other.id == album.id));
    assert!(library.artists().await.unwrap().iter().any(|other| other.id == artist.artist.id));
    assert_eq!(library.album("al_none").await, Err(ReadError::Gone));
    let found = library.search(&album.name).await.unwrap();
    assert!(found.albums.iter().any(|other| other.id == album.id), "{}", album.name);
    assert_eq!(library.search("  ").await.unwrap(), Default::default());
    let first = library.search("s").await.unwrap();
    assert!(first.songs.len() == 20 && first.total.songs > 20, "{:?}", first.total);
    let more = library.search_more("s", FoundKind::Songs, 20, 5).await.unwrap();
    assert_eq!((more.songs.len(), more.total.songs, more.albums.len()), (5, first.total.songs, 0));
    assert!(more.songs.iter().all(|song| first.songs.iter().all(|other| other.id != song.id)));
    assert!(library.recent_artists(3).await.unwrap().len() <= 3);
    let all_queues = library.all_queues().await.unwrap();
    assert!(all_queues.iter().all(|queue| queue.played_by.is_some()), "each was written by a device");
    assert!(!library.software().await.unwrap().version.is_empty());
    assert!(!library.stations().await.unwrap().is_empty());
    for playlist in library.playlists().await.unwrap() {
        assert!(playlist.owner.is_some() && playlist.updated_at.is_some());
        assert!(playlist.cover.is_none() || playlist.mosaic.is_none());
    }

    let cover = album.cover.as_ref().unwrap();
    let file = library.cover(cover, 150).await.unwrap();
    let picture = std::fs::read(&file).unwrap();
    assert_eq!(&picture[8..12], b"WEBP");
    std::fs::write(&file, "damaged").unwrap();
    assert_eq!(library.cover_again(cover, 150).await.unwrap(), file);
    assert_eq!(std::fs::read(&file).unwrap(), picture);

    // Only with the id: the core reads the colours itself, and they are those of the list.
    client.showing(Showing::Own { cover: album.cover.clone(), palette: None });
    let colour = |update| match update {
        Update::Colour(colour) if colour.cover.as_ref() == Some(cover) => Some(colour.palette),
        _ => None,
    };
    assert_eq!(wait(&mut updates, colour).await, album.accent.unwrap());

    let was = page.album.user_rating;
    let new = if was == 5 { 4 } else { 5 };
    let rated = |wanted: u8| {
        let id = &album.id;
        move |update| match update {
            Update::Rated { album_id, rating } => (album_id == *id && rating == wanted).then_some(()),
            Update::Notice(notice) => panic!("{notice:?}"),
            _ => None,
        }
    };
    client.rate(&album.id, new, was);
    wait(&mut updates, rated(new)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(library.album(&album.id).await.unwrap().album.user_rating, new);
    client.rate(&album.id, was, new);
    wait(&mut updates, rated(was)).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    client.volume(0.4, true);
    assert!(client.quit(Duration::from_secs(2)));
    assert_eq!(library.album(&album.id).await, Err(ReadError::NoAnswer), "the core has ended");
    let (client, mut updates) = start();
    assert!(matches!(updates.next().await.unwrap(), Update::Volume { level: 0.4, muted: true }));
    client.volume(1.0, false);
    assert!(client.quit(Duration::from_secs(2)));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
}

/// REQ-BRW-13
#[tokio::test]
#[ignore = "needs a test server"]
async fn waveforms() {
    let http = signed_in().await;
    let (client, _updates) =
        Client::start(http.clone(), account(), Arc::new(SystemClock::default()), |_| None).unwrap();
    let library = client.library();
    let albums = library.first_albums(AlbumOrder::Title, 1).await.unwrap();
    let page = library.album(&albums[0].id).await.unwrap();
    // It may have to be computed first.
    let reading = library.waveform(&page.songs[0].id);
    let waveform = tokio::time::timeout(Duration::from_secs(30), reading).await.unwrap().unwrap().unwrap();
    assert!(waveform.0.contains(&1.0), "the loudest part is 1");
    assert_eq!(library.waveform("so_unknown").await, Ok(None));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
}
