//! The core with its real player, silent, and a second device, against a test server. Started by `scripts/check-live`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use segno_client::{
    api::{LiveView, QueueState},
    client::{Account, Client, Update, Updates},
    clock::SystemClock,
    device::{Device, DeviceKind},
    http::Http,
    machine::{
        edit::{Edit, Songs},
        holder::Here,
        lane::{Load, Notice, Press},
    },
    player::Player,
    secret::Secret,
    session::{SignedOut, sign_in, sign_out},
};
use segno_player_mpv::{MpvPlayer, Output};
use serde_json::Value;

fn variable(name: &str) -> String {
    std::env::var(name).unwrap()
}

fn account() -> Account {
    let folder = std::env::temp_dir().join(format!("segno-tests-{}", std::process::id()));
    Account { cache: folder.join("cache"), folder, server_id: "test".into(), user_id: "test".into() }
}

fn device() -> Device {
    Device {
        install_id: "segno-desktop-live-player".into(),
        name: "Segno player test".into(),
        platform: "linux".into(),
        model: None,
        app: "segno-linux".into(),
        app_name: "Segno for Linux".into(),
        app_version: "0.1.0".into(),
        kind: DeviceKind::Desktop,
        player: true,
    }
}

/// The second device, `segno-connect-client`, as a process of its own.
struct Dummy(Child);

impl Dummy {
    fn start() -> Self {
        let mut command = Command::new("python3");
        command.current_dir(variable("DUMMY")).stdout(Stdio::null()).stderr(Stdio::null());
        command.args(["-m", "segno_connect", "--url", &format!("http://{}", variable("SEGNO_ADDRESS"))]);
        command.args(["--name", "Segno test dummy", "--token-file", &variable("DUMMY_TOKEN")]);
        Self(command.args(["run", "--control", "127.0.0.1:4711"]).spawn().unwrap())
    }

    fn ask(&self, words: &str) -> Value {
        let script = "import json,sys,urllib.request as u\n\
            r=u.Request('http://127.0.0.1:4711/',json.dumps({'words':sys.argv[1:]}).encode())\n\
            print(u.urlopen(r,timeout=10).read().decode())";
        let answer = Command::new("python3").args(["-c", script]).args(words.split(' ')).output().unwrap();
        serde_json::from_slice::<Value>(&answer.stdout)
            .map_or(Value::Null, |mut answer| answer["result"].take())
    }

    async fn is(&self, what: &str, wanted: impl Fn(&Value) -> bool) {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let status = self.ask("status");
            if wanted(&status) {
                return;
            }
            assert!(Instant::now() < end, "the dummy is not {what}: {status}");
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

impl Drop for Dummy {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct App {
    client: Client,
    updates: Updates,
}

impl App {
    /// Waits until view and player are as wanted.
    async fn until(&mut self, what: &str, wanted: impl Fn(&LiveView, Option<&Here>) -> bool) {
        let (mut last, mut notices) = (None, Vec::<Notice>::new());
        let wait = async {
            loop {
                match self.updates.next().await.unwrap() {
                    Update::Live { view, here, .. } => {
                        if wanted(&view, here.as_ref()) {
                            return;
                        }
                        last = Some((
                            view.queue.as_ref().map(|it| (it.current_index, it.state, it.version)),
                            here,
                        ));
                    }
                    Update::Notice(notice) => notices.push(notice),
                    _ => {}
                }
            }
        };
        if tokio::time::timeout(Duration::from_secs(8), wait).await.is_err() {
            panic!("not {what}: {last:?}, notices {notices:?}");
        }
    }

    async fn press(&mut self, press: Press, what: &str, wanted: impl Fn(&LiveView, Option<&Here>) -> bool) {
        self.client.press(press);
        self.until(what, wanted).await;
    }
}

fn state(view: &LiveView) -> Option<(usize, QueueState)> {
    view.queue.as_ref().map(|queue| (queue.current_index, queue.state))
}

fn holder(view: &LiveView) -> Option<&str> {
    Some(view.queue.as_ref()?.lease.as_ref()?.device_name.as_str())
}

const ME: Option<&str> = Some("Segno player test");
const DUMMY: Option<&str> = Some("Segno test dummy");

#[tokio::test]
#[ignore = "needs a test server"]
async fn plays_an_album_and_hands_it_over_and_back() {
    let _ = tracing_subscriber::fmt().with_test_writer().without_time().with_ansi(false).try_init();
    let password = Secret::new(variable("SEGNO_PASSWORD"));
    let session =
        sign_in(&variable("SEGNO_ADDRESS"), &variable("SEGNO_USER"), &password, &device()).await.unwrap();
    let http = Http::new(&session.address, &device()).unwrap().with_token(session.token);
    let dummy = Dummy::start();
    let player = |tell| {
        Some(Box::new(MpvPlayer::start("Segno test", &Output::Silent, tell).unwrap()) as Box<dyn Player>)
    };
    let (client, updates) =
        Client::start(http.clone(), account(), Arc::new(SystemClock::default()), player).unwrap();
    let mut app = App { client, updates };

    let albums: Value = http.get("albums?limit=50").await.unwrap();
    let mut albums = albums["items"].as_array().unwrap().iter();
    let album = albums.find(|album| album["songCount"].as_u64() >= Some(4)).unwrap();
    let album = album["id"].as_str().unwrap().to_owned();
    let load = Press::Load { what: Load::Album(album), index: 1, position_ms: 0 };
    let plays = |index: usize| {
        move |view: &LiveView, here: Option<&Here>| {
            state(view) == Some((index, QueueState::Playing))
                && holder(view) == ME
                && here.is_some_and(|here| here.index == Some(index))
        }
    };
    app.press(load, "playing", plays(1)).await;
    app.press(Press::Next, "at the next song", plays(2)).await;

    // A jump right after an edit, as soon as the view shows the new song.
    let live: LiveView = http.get("live").await.unwrap();
    let first = live.queue.unwrap().items[0].clone();
    let is_in = |view: &LiveView, _: Option<&Here>| view.queue.as_ref().unwrap().items.get(3) == Some(&first);
    let insert = Press::Edit(Edit::PlayNext(Songs::Ids(vec![first.clone()])));
    app.press(insert, "showing the song that was added", is_in).await;
    let jump = Press::Jump { index: 3, song_id: first.clone() };
    app.press(jump, "at the song that was added", plays(3)).await;
    app.press(Press::Previous, "back from it", plays(2)).await;

    // The end of a song: the player goes on by itself, and Segno learns it.
    let duration = |view: &LiveView| view.queue.as_ref()?.now.as_ref().map(|now| now.duration_ms);
    let live: LiveView = http.get("live").await.unwrap();
    let near_end = Press::Seek { position_ms: duration(&live).unwrap() - 3_000 };
    app.client.press(near_end);
    app.until("at the song after", plays(3)).await;

    let paused = |index| {
        move |view: &LiveView, here: Option<&Here>| {
            state(view) == Some((index, QueueState::Paused)) && holder(view).is_none() && here.is_none()
        }
    };
    app.press(Press::Previous, "back", plays(2)).await;
    app.press(Press::Pause, "paused", paused(2)).await;
    app.press(Press::Play, "playing again", plays(2)).await;
    // Play right after Pause must not be lost, nor pause what it started.
    app.client.press(Press::Pause);
    app.press(Press::Play, "playing after a quick pause", plays(2)).await;

    // The dummy as a remote.
    dummy.is("connected", |status| status["connected"] == true).await;
    dummy.ask("next");
    app.until("moved by the remote", plays(3)).await;
    dummy.ask("pause");
    app.until("paused by the remote", paused(3)).await;
    dummy.ask("play");
    app.until("started by the remote", plays(3)).await;

    // Play On, there and back.
    let to = dummy.ask("status")["device"]["id"].as_str().unwrap().to_owned();
    let there = |view: &LiveView, here: Option<&Here>| {
        state(view) == Some((3, QueueState::Playing)) && holder(view) == DUMMY && here.is_none()
    };
    app.press(Press::Transfer { device_id: to }, "on the dummy", there).await;
    dummy.is("playing", |status| status["bot"]["playing"] == true).await;
    app.press(Press::Previous, "moved on the dummy", |view, _| holder(view) == DUMMY).await;
    let me = http.get::<Value>("me").await.unwrap()["device"]["id"].as_str().unwrap().to_owned();
    dummy.ask(&format!("transfer {me}"));
    app.until("back here", |view, here| holder(view) == ME && here.is_some()).await;
    dummy.is("silent", |status| status["bot"]["playing"] == false).await;

    let start = Instant::now();
    assert!(app.client.quit(Duration::from_millis(2_500)));
    assert!(start.elapsed() < Duration::from_secs(2), "quitting took {:?}", start.elapsed());
    let live: LiveView = http.get("live").await.unwrap();
    assert_eq!((state(&live).map(|it| it.1), holder(&live)), (Some(QueueState::Paused), None));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
}

/// The way to Segno, which can be cut.
#[derive(Clone)]
struct Way {
    address: String,
    open: tokio::sync::watch::Sender<bool>,
}

impl Way {
    async fn start(to: String) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let open = tokio::sync::watch::Sender::new(true);
        let gate = open.clone();
        tokio::spawn(async move {
            while let Ok((mut here, _)) = listener.accept().await {
                let (mut gate, to) = (gate.subscribe(), to.clone());
                tokio::spawn(async move {
                    if !*gate.borrow_and_update() {
                        return;
                    }
                    let mut there = tokio::net::TcpStream::connect(to).await.unwrap();
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut here, &mut there) => {}
                        _ = gate.changed() => {}
                    }
                });
            }
        });
        Self { address, open }
    }
}

/// The test waits for the end of the first song, and the second one must last until all is counted. Gives the album of the
/// first one too.
async fn short_song_and_a_longer_one(http: &Http) -> (String, String, String) {
    let text = |value: &Value| value["id"].as_str().unwrap().to_owned();
    let albums: Value = http.get("albums?limit=500").await.unwrap();
    let (mut short, mut long) = (None, None);
    for album in albums["items"].as_array().unwrap() {
        let id = text(album);
        let album: Value = http.get(&format!("albums/{id}?include=songs")).await.unwrap();
        for song in album["songs"].as_array().unwrap() {
            match song["durationMs"].as_u64() {
                Some(6_000..=9_000) => short = short.or_else(|| Some((id.clone(), text(song)))),
                Some(20_000..) => long = long.or_else(|| Some(text(song))),
                _ => {}
            }
        }
        if let (Some((album, short)), Some(long)) = (&short, &long) {
            return (album.clone(), short.clone(), long.clone());
        }
    }
    panic!("the test needs a song of 6 to 9 seconds and one of 20 or more among the first 500 albums");
}

/// REQ-PLY-07, 08, 12, SND-04: the music goes on, Segno learns what plays, and every play counts once.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a test server"]
async fn an_outage() {
    let _ = tracing_subscriber::fmt().with_test_writer().with_ansi(false).try_init();
    let password = Secret::new(variable("SEGNO_PASSWORD"));
    let session =
        sign_in(&variable("SEGNO_ADDRESS"), &variable("SEGNO_USER"), &password, &device()).await.unwrap();
    let http = Http::new(&session.address, &device()).unwrap().with_token(session.token.clone());
    let way = Way::start(variable("SEGNO_ADDRESS")).await;
    let cut = Http::new(&way.address, &device()).unwrap().with_token(session.token);
    let player = |tell| {
        Some(Box::new(MpvPlayer::start("Segno test", &Output::Silent, tell).unwrap()) as Box<dyn Player>)
    };
    let (client, updates) = Client::start(cut, account(), Arc::new(SystemClock::default()), player).unwrap();
    let mut app = App { client, updates };

    let (album, short, after) = short_song_and_a_longer_one(&http).await;
    let plays = async || {
        let album: Value = http.get(&format!("albums/{album}?include=songs")).await.unwrap();
        let song = album["songs"].as_array().unwrap().iter().find(|song| song["id"] == *short).unwrap();
        song["playCount"].as_u64().unwrap()
    };
    let load = || {
        let songs = Load::Songs { ids: vec![short.clone(), after.clone()], name: Some("Segno test".into()) };
        Press::Load { what: songs, index: 0, position_ms: 0 }
    };
    let at = |index: usize| {
        move |view: &LiveView, here: Option<&Here>| {
            state(view) == Some((index, QueueState::Playing))
                && holder(view) == ME
                && here.is_some_and(|it| it.index == Some(index))
        }
    };
    let counted = async |wanted: u64, otherwise: &str| {
        let end = Instant::now() + Duration::from_secs(12);
        while plays().await < wanted {
            assert!(Instant::now() < end, "{otherwise}");
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    };
    let before = plays().await;
    app.press(load(), "playing", at(0)).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    app.until("at the second song", at(1)).await;
    counted(before + 1, "Segno did not count the play it saw").await;

    app.press(load(), "playing again", at(0)).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    way.open.send_replace(false);
    app.until("at the second song, unseen", |view, here| {
        state(view).unwrap().0 == 0 && here.is_some_and(|here| here.index == Some(1))
    })
    .await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(plays().await, before + 1);
    way.open.send_replace(true);
    app.until("seen at the second song", at(1)).await;
    counted(before + 2, "the play of the outage does not count").await;
    app.press(Press::Pause, "paused", |view, here| {
        state(view) == Some((1, QueueState::Paused)) && here.is_none()
    })
    .await;
    assert_eq!(plays().await, before + 2, "once, not twice");
    assert!(app.client.quit(Duration::from_millis(2_500)));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
}
