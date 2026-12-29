//! The running core against a push channel over a real socket.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use segno_client::{
    api::{Album, Cover},
    client::{Account, Client, Update, Updates},
    clock::SystemClock,
    device::{Device, DeviceKind},
    http::Http,
    library::{AlbumOrder, ReadError, Reading, Versions, Waveform},
    machine::{
        edit::{Edit, Songs},
        lane::Press,
        link::{Connection, Why},
    },
    player::{Command, Player},
    secret::Secret,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    task::JoinSet,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::server::{Request, Response},
        protocol::{CloseFrame, frame::coding::CloseCode},
    },
};

const HELLO: &str = r#"{"id":"41","type":"hello","serverTime":"2026-12-22T04:00:00.000Z",
    "data":{"serverId":"s","deviceId":"d","boot":1,"heartbeatMs":25000,"liveRevision":41,"resumed":false}}"#;

/// As Segno refuses a token.
const REFUSED: &str = r#"{"type":"urn:segno:problem:unauthorized","title":"Unauthorized","status":401,
    "code":"unauthorized","instance":"/api/v1/events"}"#;

fn account() -> Account {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("segno-tests-{}-{n}", std::process::id()));
    Account { cache: folder.join("cache"), folder, server_id: "test".into(), user_id: "test".into() }
}

fn device() -> Device {
    Device {
        install_id: "install-1".into(),
        name: "PC".into(),
        platform: "linux".into(),
        model: None,
        app: "segno-linux".into(),
        app_name: "Segno for Linux".into(),
        app_version: "0.1.0".into(),
        kind: DeviceKind::Desktop,
        player: true,
    }
}

type Socket = WebSocketStream<TcpStream>;

fn live(id: u64, version: u64) -> String {
    format!(
        r#"{{"id":"{id}","type":"live.updated","serverTime":"2026-12-22T04:00:00.100Z","data":{{"liveRevision":{id},
        "serverTime":"2026-12-22T04:00:00.100Z","live":{{"liveRevision":{id},"serverTime":"2026-12-22T04:00:00.100Z",
        "queue":{{"id":"q_1","itemsVersion":{version},"entries":[{{"entryId":"e_1","songId":"so_1","albumId":"al_1"}}],
        "playback":{{"entryId":"e_1","songId":"so_1","index":0,"positionMs":0,"playInstanceId":"pi_1"}},
        "positionMsAt":1500,"state":"playing","version":{version},
        "now":{{"songId":"so_1","title":"So What","artistName":"Miles","albumId":"al_1","albumName":"Kind of Blue","durationMs":562000}}}},
        "activePlayer":null,"devices":[]}}}}}}"#
    )
}

struct Segno {
    listener: TcpListener,
    /// Connections that have said nothing yet. The HTTP client opens some that it never uses.
    silent: Mutex<JoinSet<Option<TcpStream>>>,
}

impl Segno {
    async fn start() -> (Self, Client, Updates) {
        Self::start_with(account()).await
    }

    async fn start_with(account: Account) -> (Self, Client, Updates) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = Http::new(&listener.local_addr().unwrap().to_string(), &device()).unwrap();
        let http = http.with_token(Secret::new("tok-1"));
        let (client, updates) =
            Client::start(http, account, Arc::new(SystemClock::default()), |_| None).unwrap();
        (Self { listener, silent: Mutex::default() }, client, updates)
    }

    /// The next connection with a request.
    async fn connection(&self) -> TcpStream {
        let mut silent = self.silent.lock().await;
        let speaks = async {
            loop {
                tokio::select! {
                    accepted = self.listener.accept() => {
                        let (socket, _) = accepted.unwrap();
                        silent.spawn(async move { (socket.peek(&mut [0]).await.ok()? > 0).then_some(socket) });
                    }
                    Some(socket) = silent.join_next() => if let Some(socket) = socket.unwrap() { break socket },
                }
            }
        };
        within(speaks).await
    }

    /// The next push channel, and the address it asked for.
    #[allow(clippy::result_large_err)]
    async fn accept(&self) -> (Socket, String) {
        let socket = loop {
            let mut socket = self.connection().await;
            let mut start = [0; 19];
            while within(socket.peek(&mut start)).await.unwrap() < start.len() {}
            if start == *b"GET /api/v1/events " || start == *b"GET /api/v1/events?" {
                break socket;
            }
            // The core asks for more than these tests are about.
            let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n").await;
        };
        let mut path = String::new();
        let look = |request: &Request, response: Response| {
            assert_eq!(request.headers()["authorization"], "Bearer tok-1");
            assert!(request.headers()["segno-device"].to_str().unwrap().contains("install-1"));
            path = request.uri().to_string();
            Ok(response)
        };
        let socket = tokio_tungstenite::accept_hdr_async(socket, look).await.unwrap();
        (socket, path)
    }

    /// The next upload of plays, which gets this answer.
    async fn upload(&self, answer: &str) -> String {
        loop {
            let mut socket = self.connection().await;
            let mut request = Vec::new();
            // The body is JSON and ends with the plays.
            while !request.ends_with(b"]}") && !request.starts_with(b"GET ") {
                assert!(within(socket.read_buf(&mut request)).await.unwrap() > 0);
            }
            let request = String::from_utf8(request).unwrap();
            let is_upload = request.starts_with("POST /api/v1/plays ");
            let answer = if is_upload { answer } else { "404 Not Found\r\ncontent-length: 0\r\n\r\n" };
            socket.write_all(format!("HTTP/1.1 {answer}").as_bytes()).await.unwrap();
            if is_upload {
                return request;
            }
        }
    }

    /// Answers the next request for `path` and gives it.
    async fn answer(&self, path: &str, status: &str, headers: &str, body: &str) -> String {
        let (socket, request) = self.asked(path).await;
        reply(socket, status, headers, body).await;
        request
    }

    /// The next request for `path`, which waits for its answer. Others get none that says anything.
    async fn asked(&self, path: &str) -> (TcpStream, String) {
        loop {
            let mut socket = self.connection().await;
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(within(socket.read_buf(&mut request)).await.unwrap() > 0);
            }
            let request = String::from_utf8(request).unwrap();
            if request.starts_with(&format!("GET /api/v1/{path} "))
                || request.starts_with(&format!("DELETE /api/v1/{path} "))
            {
                return (socket, request);
            }
            reply(socket, "503 No", "", "").await;
        }
    }

    /// The next rating, which waits for its answer.
    async fn rating(&self) -> (TcpStream, String) {
        loop {
            let mut socket = self.connection().await;
            let mut request = Vec::new();
            while !request.ends_with(b"}") && !request.starts_with(b"GET ") {
                assert!(within(socket.read_buf(&mut request)).await.unwrap() > 0);
            }
            if request.starts_with(b"PUT /api/v1/albums/al_1/rating ") {
                return (socket, String::from_utf8(request).unwrap());
            }
            reply(socket, "503 No", "", "").await;
        }
    }

    /// The next edit of the queue, which waits for its answer.
    async fn edit(&self) -> (TcpStream, String) {
        loop {
            let mut socket = self.connection().await;
            let mut request = Vec::new();
            while !request.ends_with(b"}") && !request.starts_with(b"GET ") {
                assert!(within(socket.read_buf(&mut request)).await.unwrap() > 0);
            }
            let request = String::from_utf8(request).unwrap();
            if request.contains(r#""action":"edit_"#) {
                return (socket, request);
            }
            reply(socket, "503 No", "", "").await;
        }
    }

    /// The next question for a waveform, which waits for its answer.
    async fn waveform(&self) -> (TcpStream, String) {
        loop {
            let mut socket = self.connection().await;
            let mut request = Vec::new();
            while !request.ends_with(b"}") && !request.starts_with(b"GET ") {
                assert!(within(socket.read_buf(&mut request)).await.unwrap() > 0);
            }
            let request = String::from_utf8(request).unwrap();
            if request.starts_with("POST /api/v1/batch/waveforms ") {
                return (socket, request);
            }
            reply(socket, "503 No", "", "").await;
        }
    }

    async fn answer_waveform(&self, answer: &str) {
        reply(self.waveform().await.0, "200 OK", "", answer).await;
    }

    async fn asks_for_no_waveform(&self) {
        let question = tokio::time::timeout(Duration::from_millis(300), self.waveform()).await;
        assert!(question.is_err(), "{question:?}");
    }

    async fn online(&self, updates: &mut Updates) -> Socket {
        let (mut socket, path) = self.accept().await;
        assert_eq!(path, "/api/v1/events");
        socket.send(Message::text(HELLO)).await.unwrap();
        socket.send(Message::text(live(42, 7))).await.unwrap();
        assert!(matches!(next(updates).await, Update::Connection(Connection::Online)));
        assert_eq!(version(next(updates).await), 7);
        socket
    }
}

const PENDING: &str = r#"{"items":{},"pending":["so_1"],"missing":[]}"#;
const MISSING: &str = r#"{"items":{},"pending":[],"missing":["so_1"]}"#;

/// Segno's answer with a waveform that has the same bar everywhere.
fn computed(bar: f32) -> String {
    let words = [2_u32.to_be_bytes(), 200_u32.to_be_bytes()].into_iter().chain([bar.to_be_bytes(); 200]);
    let data = STANDARD.encode(words.flatten().collect::<Vec<_>>());
    format!(r#"{{"items":{{"so_1":{{"etag":"e","data":"{data}"}}}},"pending":[],"missing":[]}}"#)
}

async fn bar(reading: Reading<Option<Waveform>>) -> f32 {
    within(reading).await.unwrap().unwrap().0[199]
}

async fn tell(socket: &mut Socket, id: u64, kind: &str, data: &str) {
    let event =
        format!(r#"{{"id":"{id}","type":"{kind}","serverTime":"2026-12-22T04:00:00.200Z","data":{data}}}"#);
    socket.send(Message::text(event)).await.unwrap();
}

/// Until the core has carried out what it was told.
async fn page_again(updates: &mut Updates) {
    while !matches!(next(updates).await, Update::ReadPageAgain) {}
}

async fn reply(mut socket: TcpStream, status: &str, headers: &str, body: &str) {
    // A connection that is used again would bring no request here.
    let close = format!("connection: close\r\ncontent-length: {}\r\n", body.len());
    let answer = format!("HTTP/1.1 {status}\r\n{headers}{close}\r\n{body}");
    socket.write_all(answer.as_bytes()).await.unwrap();
}

async fn within<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), future).await.expect("nothing happened for 5 s")
}

async fn next(updates: &mut Updates) -> Update {
    loop {
        match within(updates.next()).await.unwrap() {
            Update::Volume { .. } => {}
            update => return update,
        }
    }
}

fn version(update: Update) -> u64 {
    match update {
        Update::Live { view, place, .. } => {
            assert_eq!(place.unwrap().position_ms, 1500);
            view.queue.as_ref().unwrap().version
        }
        other => panic!("not a live view: {other:?}"),
    }
}

#[tokio::test]
async fn follows_the_live_view_and_answers_pings() {
    let (segno, _client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    socket.send(Message::text("no event at all")).await.unwrap();
    socket.send(Message::text(r#"{"id":43,"type":"live.updated","data":{"queue":7}}"#)).await.unwrap();
    socket.send(Message::text(live(44, 8))).await.unwrap();
    assert_eq!(version(next(&mut updates).await), 8);

    socket.send(Message::Ping("beat".into())).await.unwrap();
    assert_eq!(within(socket.next()).await.unwrap().unwrap(), Message::Pong("beat".into()));
}

/// REQ-DSK-06: a frame shows by Segno's clock that this computer stood still. It counts only on the new connection.
#[tokio::test]
async fn a_frame_after_a_standstill_is_not_carried_out() {
    let (segno, _client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    socket.send(Message::text(live(43, 8).replace("04:00:00", "04:01:00"))).await.unwrap();
    let (mut socket, path) = segno.accept().await;
    assert_eq!(path, "/api/v1/events?since=42");
    socket.send(Message::text(HELLO.replace("04:00:00", "04:01:00"))).await.unwrap();
    socket.send(Message::text(live(43, 9).replace("04:00:00", "04:01:00"))).await.unwrap();
    loop {
        if let update @ Update::Live { .. } = next(&mut updates).await {
            break assert_eq!(version(update), 9);
        }
    }
}

/// Whatever counts from the volume needs the one there is now.
#[tokio::test]
async fn a_changed_volume_is_told() {
    let (_segno, client, mut updates) = Segno::start().await;
    client.volume(0.25, true);
    let told = |update| matches!(update, Update::Volume { level: 0.25, muted: true });
    while !told(within(updates.next()).await.unwrap()) {}
}

/// REQ-PLY-12: neither a new play nor a new connection is needed.
#[tokio::test]
async fn an_upload_that_failed_is_tried_again() {
    let folder = std::env::temp_dir().join(format!("segno-tests-upload-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let now = jiff::Timestamp::now();
    let play = format!(r#"[{{"playInstanceId":"pi_1","songId":"so_1","queueId":"q","playedAt":"{now}"}}]"#);
    let file = folder.join("plays-v2-test-test.json");
    std::fs::write(&file, play).unwrap();
    let account = Account { cache: folder.join("cache"), folder: folder.clone(), ..account() };
    let (segno, _client, mut updates) = Segno::start_with(account).await;
    let _socket = segno.online(&mut updates).await;

    let first = segno.upload("503 Service Unavailable\r\ncontent-length: 0\r\n\r\n").await;
    assert!(first.contains(r#""playInstanceId":"pi_1""#), "{first}");
    let body = r#"{"accepted":["pi_1"]}"#;
    let second = segno
        .upload(&format!(
            "200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        ))
        .await;
    assert!(second.contains(r#""playInstanceId":"pi_1""#), "{second}");
    let sent = async {
        while std::fs::read(&file).unwrap() != b"[]" {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    within(sent).await;
    let _ = std::fs::remove_dir_all(folder);
}

/// REQ-BRW-11: Segno is asked for its sizes only until it has answered once.
#[tokio::test]
async fn covers_on_this_computer_need_no_answer() {
    let folder = std::env::temp_dir().join(format!("segno-tests-covers-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("covers")).unwrap();
    let file = folder.join("covers/cv_1-192-7");
    std::fs::write(&file, "picture").unwrap();
    let account = Account { cache: folder.clone(), folder: folder.clone(), ..account() };
    let cover = Cover { id: "cv_1".into(), generated: false };

    let (segno, client, _updates) = Segno::start_with(account.clone()).await;
    assert_eq!(client.library().cover_size(100), 100, "not known yet");
    let reading = client.library().cover(&cover, 100);
    let server = r#"{"id":"s","covers":{"sizes":[192,472],"version":"7"}}"#;
    let serve = async {
        loop {
            let (mut socket, _) = segno.listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(socket.read_buf(&mut request).await.unwrap() > 0);
            }
            if request.starts_with(b"GET /api/v1/server ") {
                let answer = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{server}", server.len());
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
        }
    };
    let shown = async {
        tokio::select! { shown = reading => shown, () = serve => unreachable!() }
    };
    assert_eq!(within(shown).await.unwrap(), file);
    assert_eq!([100, 193, 900].map(|pixels| client.library().cover_size(pixels)), [192, 472, 472]);
    drop(client);

    // This Segno never answers.
    let (_segno, client, _updates) = Segno::start_with(account).await;
    assert_eq!(within(client.library().cover(&cover, 100)).await.unwrap(), file);
    let _ = std::fs::remove_dir_all(folder);
}

/// REQ-BRW-10: a page can show the beginning of a list at once. When the list changed before the rest was there, nothing
/// is missing or there twice.
#[tokio::test]
async fn a_list_that_changes_while_it_is_read() {
    let (segno, client, _updates) = Segno::start().await;
    let page = |generation: &str, ids: std::ops::Range<usize>, total: usize| {
        let items: Vec<_> = ids.map(|id| format!(r#"{{"id":"ar_{id}"}}"#)).collect();
        format!(r#"{{"items":[{}],"total":{total},"generation":"{generation}"}}"#, items.join(","))
    };
    let [first, rest] =
        ["limit=120&offset=0", "limit=500&offset=120"].map(|part| format!("artists?sort=name&{part}"));
    let etag = "etag: \"1\"\r\n";

    let start = client.library().artists_start();
    segno.answer(&first, "200 OK", etag, &page("g_1", 0..120, 122)).await;
    let start = within(start).await.unwrap();
    assert_eq!((start.items.len(), start.total), (120, Some(122)));

    let whole = client.library().artists();
    let asked = segno.answer(&first, "304 Not Modified", etag, "").await;
    assert!(asked.contains("if-none-match: \"1\""));
    // One is new at the top.
    segno.answer(&rest, "200 OK", "", &page("g_2", 119..122, 123)).await;
    segno.answer(&first, "200 OK", "", &page("g_2", 0..120, 123)).await;
    // A scan goes on: it changed again, and still there is a list after the second time.
    segno.answer(&rest, "200 OK", "", &page("g_3", 120..123, 123)).await;
    let ids: Vec<_> = within(whole).await.unwrap().iter().map(|artist| artist.id.clone()).collect();
    assert_eq!(ids, (0..123).map(|id| format!("ar_{id}")).collect::<Vec<_>>());
}

/// REQ-BRW-12: playlists are deleted last-write-wins in Connect v2.
#[tokio::test]
async fn a_playlist_is_deleted_as_it_was_seen() {
    let (segno, client, _updates) = Segno::start().await;
    let problem = |code: &str| format!(r#"{{"code":"{code}"}}"#);
    for (status, body, expected) in [
        ("204 No Content", String::new(), Ok::<_, ReadError>(true)),
        ("404 Not Found", problem("not_found"), Ok(true)),
        ("403 Forbidden", problem("forbidden"), Err(ReadError::Failed)),
    ] {
        let deleting = client.library().delete_playlist("pl_1", 7);
        let request = segno.answer("playlists/pl_1", status, "", &body).await;
        assert!(request.starts_with("DELETE "), "{request}");
        assert_eq!(within(deleting).await, expected);
    }
}

/// Segno answers 304 when only resume points moved (§2.7). Without the events, a cover's play button would go on at the
/// old place.
#[tokio::test]
async fn lists_of_albums_follow_the_resume_points() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let point = |index: usize, minute: usize| {
        format!(
            r#"{{"kind":"album","targetId":"al_1","songId":"so_{index}","index":{index},"positionMs":7000,
            "updatedAt":"2026-12-22T04:{minute:02}:00Z","updatedBy":null}}"#
        )
    };
    let event = |id: u64, kind: &str, data: &str| {
        Message::text(format!(
            r#"{{"id":"{id}","type":"{kind}","serverTime":"2026-12-22T04:00:01Z","data":{data}}}"#
        ))
    };
    let list =
        |point: &str| format!(r#"{{"items":[{{"id":"al_1","resume":{point}}},{{"id":"al_2"}}],"total":2}}"#);
    let fields = "fields=id,name,letter,artistName,credit,artists,isCompilation,year,releaseDate,originalReleaseDate,\
        songCount,durationMs,cover,accent,windowColors,createdAt,lastStartedAt,userRating,progress,resume";
    let whole = format!("albums?sort=name&{fields}&limit=120&offset=0");
    let shelf = format!("albums?sort=added&{fields}&limit=9");
    let etag = "etag: W/\"1\"\r\n";
    let places = |albums: Vec<Arc<Album>>| -> Vec<Option<usize>> {
        albums.iter().map(|album| album.resume.as_ref().map(|point| point.index)).collect()
    };
    let again = |update| assert!(matches!(update, Update::ReadPageAgain), "{update:?}");

    for (path, is_shelf) in [(&whole, false), (&shelf, true)] {
        let read = async |status, body: &str| {
            let library = client.library();
            let reading = if is_shelf {
                library.first_albums(AlbumOrder::Added, 9)
            } else {
                library.albums(AlbumOrder::Title)
            };
            let request = segno.answer(path, status, etag, body).await;
            (places(within(reading).await.unwrap()), request.contains("if-none-match"))
        };
        let unchanged = "304 Not Modified";
        assert_eq!(read("200 OK", &list(&point(1, 10))).await, (vec![Some(1), None], false));
        socket.send(event(43, "resume.updated", &point(4, 20))).await.unwrap();
        again(next(&mut updates).await);
        assert_eq!(read(unchanged, "").await, (vec![Some(4), None], true));
        // This answer is newer than the last event.
        assert_eq!(read("200 OK", &list(&point(5, 30))).await.0, [Some(5), None]);
        socket.send(event(44, "resume.deleted", r#"{"kind":"album","targetId":"al_1"}"#)).await.unwrap();
        again(next(&mut updates).await);
        assert_eq!(read(unchanged, "").await.0, [None, None]);
        // Events were missed, so Segno has to send the whole list.
        socket.send(event(45, "resync", r#"{"reason":"gap"}"#)).await.unwrap();
        again(next(&mut updates).await);
        assert_eq!(read("200 OK", &list(&point(6, 5))).await, (vec![Some(6), None], false));
    }

    // This answer was on its way when events were missed. Its points can be old, so it is not kept.
    let reading = client.library().first_albums(AlbumOrder::Added, 9);
    let (waiting, _) = segno.asked(&shelf).await;
    socket.send(event(46, "resync", r#"{"reason":"gap"}"#)).await.unwrap();
    again(next(&mut updates).await);
    reply(waiting, "200 OK", etag, &list(&point(6, 5))).await;
    within(reading).await.unwrap();
    let _reading = client.library().first_albums(AlbumOrder::Added, 9);
    assert!(!segno.asked(&shelf).await.1.contains("if-none-match"));
}

/// Only the songs that came to the queue are read, and with an older Segno the queue.
#[tokio::test]
async fn new_songs_in_the_queue_are_read_by_their_ids() {
    for is_old in [false, true] {
        let (segno, _client, mut updates) = Segno::start().await;
        let mut socket = segno.online(&mut updates).await;
        let song =
            |id: &str| format!(r#"{{"id":"{id}","title":"{id}","artistName":"Miles","durationMs":1000}}"#);
        let queue = |ids: &[&str]| {
            let entries: Vec<_> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| format!(r#"{{"entryId":"e_{i}","songId":"{id}","albumId":"al_1"}}"#))
                .collect();
            let songs: Vec<_> = ids.iter().map(|id| format!(r#""{id}":{}"#, song(id))).collect();
            format!(
                r#"{{"id":"q_1","itemsVersion":9,"entries":[{}],"playback":{{"entryId":"e_0","songId":"{}","index":0,"positionMs":0,"playInstanceId":"pi_1"}},"positionMsAt":0,"state":"paused",
                "version":9,"songs":{{{}}}}}"#,
                entries.join(","),
                ids[0],
                songs.join(",")
            )
        };
        let shown = async |updates: &mut Updates| loop {
            if let Update::Songs { songs, .. } = next(updates).await {
                break songs.len();
            }
        };
        segno.answer("queues/q_1?include=songs", "200 OK", "", &queue(&["so_1"])).await;
        assert_eq!(shown(&mut updates).await, 1);
        let two = live(43, 8).replace(
            r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"}]"#,
            r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"},{"entryId":"e_2","songId":"so_2","albumId":"al_1"}]"#,
        );
        socket.send(Message::text(two)).await.unwrap();
        let by_ids = "songs?ids=so_2";
        if is_old {
            segno.answer(by_ids, "404 Not Found", "", r#"{"status":404,"code":"not_found"}"#).await;
            segno.answer("queues/q_1?include=songs", "200 OK", "", &queue(&["so_1", "so_2"])).await;
        } else {
            let one = format!(r#"{{"items":[{}]}}"#, song("so_2"));
            segno.answer(by_ids, "200 OK", "", &one).await;
        }
        assert_eq!(shown(&mut updates).await, 2);
    }
}

/// REQ-QUE-05: a menu needs no answer; refreshed on `live.updated` queue changes in Connect v2.
#[tokio::test]
async fn the_list_of_queues_is_kept_current() {
    let (segno, _client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let list = |ids: &[&str]| {
        let queue = |id: &&str| format!(r#"{{"id":"{id}","name":"{id}","itemCount":2}}"#);
        let items: Vec<_> = ids.iter().map(queue).collect();
        format!(r#"{{"items":[{},{{"id":"empty"}}]}}"#, items.join(","))
    };
    let shown = async |updates: &mut Updates| loop {
        if let Update::Queues(queues) = next(updates).await {
            break queues.iter().map(|queue| queue.id.clone()).collect::<Vec<_>>();
        }
    };
    let path = "queues?include=runs&limit=50";
    let request = segno.answer(path, "200 OK", "etag: one\r\n", &list(&["a"])).await;
    assert!(!request.contains("if-none-match"), "{request}");
    assert_eq!(shown(&mut updates).await, ["a"], "an empty queue is not listed");
    // A Connect v2 `live.updated` changing itemsVersion invalidates the debounced Earlier Queues cache.
    socket.send(Message::text(live(43, 8))).await.unwrap();
    let request = segno.answer(path, "304 Not Modified", "", "").await;
    assert!(request.contains("if-none-match: one\r\n"), "{request}");
    // Switching to another queue also invalidates Earlier Queues.
    let other_q = live(44, 1).replace(r#""id":"q_1""#, r#""id":"q_2""#);
    socket.send(Message::text(other_q)).await.unwrap();
    let request = segno.answer(path, "200 OK", "etag: two\r\n", &list(&["b", "a"])).await;
    assert!(request.contains("if-none-match: one\r\n"), "{request}");
    assert_eq!(shown(&mut updates).await, ["b", "a"]);
}

/// REQ-SES-06: it comes back by itself and asks for what it missed.
#[tokio::test]
async fn comes_back_after_a_break() {
    let (segno, _client, mut updates) = Segno::start().await;
    drop(segno.online(&mut updates).await);
    let (mut socket, path) = segno.accept().await;
    assert_eq!(path, "/api/v1/events?since=42");
    socket.send(Message::text(HELLO)).await.unwrap();
    socket.send(Message::text(live(50, 3))).await.unwrap();
    assert!(matches!(next(&mut updates).await, Update::ReadPageAgain));
    assert_eq!(version(next(&mut updates).await), 3, "a restored Segno is followed too");
}

#[tokio::test]
async fn quitting_tells_segno() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let quit = tokio::task::spawn_blocking(move || client.quit(Duration::from_secs(2)));
    let Message::Close(Some(frame)) = within(socket.next()).await.unwrap().unwrap() else {
        panic!("no close")
    };
    assert_eq!(u16::from(frame.code), 4000);
    assert!(quit.await.unwrap());
    assert!(within(updates.next()).await.is_none());
}

/// A rating pressed just before the end still reaches Segno: signing out ends the token right afterwards (REQ-QUE-09).
#[tokio::test]
async fn quitting_waits_for_a_rating() {
    for answers in [true, false] {
        let (segno, client, mut updates) = Segno::start().await;
        let _socket = segno.online(&mut updates).await;
        client.rate("al_1", 4, 0);
        client.rate("al_1", 5, 4);
        let asked = std::time::Instant::now();
        let quit = tokio::task::spawn_blocking(move || client.quit(Duration::from_secs(2)));
        let (socket, request) = segno.rating().await;
        assert!(request.ends_with(r#"{"rating":4}"#), "{request}");
        if answers {
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert!(!quit.is_finished());
            reply(socket, "200 OK", "", r#"{"rating":4}"#).await;
            let (socket, request) = segno.rating().await;
            assert!(request.ends_with(r#"{"rating":5}"#), "the last press counts: {request}");
            reply(socket, "200 OK", "", r#"{"rating":5}"#).await;
        }
        assert!(quit.await.unwrap());
        assert!(asked.elapsed() < Duration::from_millis(1_900), "it does not hold up the end for long");
    }
}

/// Without a player Segno must not send music here. And a core nobody holds any more ends by itself.
#[tokio::test]
async fn a_dropped_core_ends_and_one_without_a_player_says_so() {
    struct Gone(Option<std::sync::mpsc::Sender<()>>);
    impl Player for Gone {
        fn send(&self, _: Command) {}
    }
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = self.0.take().unwrap().send(());
        }
    }
    for has_player in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = Http::new(&listener.local_addr().unwrap().to_string(), &device()).unwrap();
        let (sender, gone) = std::sync::mpsc::channel();
        let player = move |_| has_player.then(|| Box::new(Gone(Some(sender))) as Box<dyn Player>);
        let (client, mut updates) =
            Client::start(http, account(), Arc::new(SystemClock::default()), player).unwrap();
        let (mut socket, _) = within(listener.accept()).await.unwrap();
        let mut request = vec![0; 4096];
        let read = within(socket.read(&mut request)).await.unwrap();
        let request = String::from_utf8_lossy(&request[..read]).into_owned();
        assert!(request.contains(if has_player { "player=1" } else { "player=0" }), "{request}");
        drop((socket, listener, client));
        within(async { while updates.next().await.is_some() {} }).await;
        assert_eq!(gone.try_recv().is_ok(), has_player, "the player goes before the core has ended");
    }
}

#[tokio::test]
async fn signed_out_by_segno() {
    let (segno, _client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let frame = CloseFrame { code: CloseCode::Policy, reason: "signed out".into() };
    socket.close(Some(frame)).await.unwrap();
    assert!(matches!(next(&mut updates).await, Update::Connection(Connection::SignedOut)));
}

#[tokio::test]
async fn a_refused_token_means_signed_out() {
    let (segno, _client, mut updates) = Segno::start().await;
    segno.answer("events", "401 Unauthorized", "", REFUSED).await;
    assert!(matches!(next(&mut updates).await, Update::Connection(Connection::SignedOut)));
}

/// REQ-SES-04: a proxy with a sign-in of its own says nothing about the token.
#[tokio::test]
async fn only_segnos_own_401_signs_out() {
    for body in ["", "<html>Sign in</html>", r#"{"code":"token_missing"}"#] {
        let (segno, client, mut updates) = Segno::start().await;
        let basic = "www-authenticate: Basic\r\n";
        segno.answer("events", "401 Unauthorized", basic, body).await;
        let shown = next(&mut updates).await;
        assert!(matches!(shown, Update::Connection(Connection::Unreachable(Why::NoAnswer))), "{shown:?}");
        let _socket = segno.online(&mut updates).await;

        let page = client.library().album("al_1");
        segno.answer("albums/al_1?include=songs", "401 Unauthorized", basic, body).await;
        assert_eq!(within(page).await.err(), Some(ReadError::NoAnswer));
        // Had that signed it out, nothing more would come.
        let page = client.library().album("al_1");
        segno.answer("albums/al_1?include=songs", "401 Unauthorized", "", REFUSED).await;
        assert!(within(page).await.is_err());
        assert!(matches!(next(&mut updates).await, Update::Connection(Connection::SignedOut)));
    }
}

/// REQ-SES-09: also when Segno takes no connection from an app that is too old. Said once, and again when it changes.
#[tokio::test]
async fn says_when_the_versions_do_not_fit() {
    let (segno, _client, mut updates) = Segno::start().await;
    let shows = async |updates: &mut Updates, why| {
        let shown = next(updates).await;
        assert!(
            matches!(shown, Update::Connection(Connection::Unreachable(shown)) if shown == why),
            "{shown:?}"
        );
    };
    let refuse = async || {
        segno.answer("events", "400 Bad Request", "", r#"{"code":"no_such_thing"}"#).await;
        segno.answer("server", "200 OK", "", r#"{"id":"s","apiVersions":[3,4]}"#).await;
    };
    refuse().await;
    assert!(matches!(next(&mut updates).await, Update::Versions(Versions::AppTooOld)));
    shows(&mut updates, Why::WrongVersion).await;
    // It still does not fit, but that is not why this one failed.
    segno.answer("events", "503 No", "", "").await;
    shows(&mut updates, Why::ServerError).await;
    refuse().await;
    shows(&mut updates, Why::WrongVersion).await;

    let (mut socket, _) = segno.accept().await;
    socket.send(Message::text(HELLO)).await.unwrap();
    segno.answer("server", "200 OK", "", r#"{"id":"s","apiVersions":[2,3]}"#).await;
    assert!(matches!(next(&mut updates).await, Update::Connection(Connection::Online)));
    assert!(matches!(next(&mut updates).await, Update::Versions(Versions::Fit)));

    // Segno was updated to an incompatible API version: stop Connect and surface WrongVersion immediately.
    drop(socket);
    let (mut socket, _) = segno.accept().await;
    socket.send(Message::text(HELLO)).await.unwrap();
    segno.answer("server", "200 OK", "", r#"{"id":"s","apiVersions":[3]}"#).await;
    loop {
        if let Update::Versions(versions) = next(&mut updates).await {
            assert_eq!(versions, Versions::AppTooOld);
            break;
        }
    }
    loop {
        if let Update::Connection(Connection::Unreachable(why)) = next(&mut updates).await {
            assert_eq!(why, Why::WrongVersion);
            break;
        }
    }
}

/// REQ-CON-13: over the network, with an album that takes longer than the song after it.
#[tokio::test]
async fn an_album_goes_into_the_queue_before_the_song_after_it() {
    let (segno, client, mut updates) = Segno::start().await;
    let _socket = segno.online(&mut updates).await;
    let append = |songs| client.press(Press::Edit(Edit::Append(songs)));
    append(Songs::Disc { album_id: "al_1".into(), number: 1 });
    let (album, _) = segno.asked("albums/al_1?include=songs").await;
    append(Songs::Ids(vec!["so_9".into()]));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let song = |id: &str, disc: &str| {
        format!(r#"{{"id":"{id}","title":"","artistName":"","durationMs":1000{disc}}}"#)
    };
    let songs = [song("a", ""), song("b", r#","disc":1"#), song("c", r#","disc":2"#)].join(",");
    let page = format!(r#"{{"album":{{"id":"al_1"}},"songs":[{songs}]}}"#);
    reply(album, "200 OK", "", &page).await;
    let mut edits = Vec::new();
    while edits.len() < 2 {
        let (socket, request) = segno.edit().await;
        edits.push(request);
        reply(socket, "200 OK", "", r#"{"liveRevision":45}"#).await;
    }
    assert!(edits[0].contains(r#"["a","b"]"#) && edits[1].contains(r#"["so_9"]"#), "{edits:?}");
}

/// REQ-BRW-13
#[tokio::test]
async fn a_waveform_comes_as_soon_as_segno_has_it() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let reading = client.library().waveform("so_1");
    let (question, request) = segno.waveform().await;
    assert!(request.ends_with(r#"{"songIds":["so_1"]}"#), "{request}");
    reply(question, "200 OK", "", PENDING).await;

    tell(&mut socket, 43, "media.ready", r#"{"kind":"waveform","ids":["so_2"]}"#).await;
    tell(&mut socket, 44, "media.ready", r#"{"kind":"download","ids":["so_1"]}"#).await;
    segno.asks_for_no_waveform().await;
    tell(&mut socket, 45, "media.ready", r#"{"kind":"waveform","ids":["so_1"]}"#).await;
    segno.answer_waveform(&computed(0.5)).await;
    assert_eq!(bar(reading).await, 0.5);
    // Nobody is asked for one that is known.
    assert_eq!(bar(client.library().waveform("so_1")).await, 0.5);
}

#[tokio::test]
async fn a_waveform_that_is_ready_before_the_answer_is_not_missed() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let reading = client.library().waveform("so_1");
    let (question, _) = segno.waveform().await;
    tell(&mut socket, 43, "media.ready", r#"{"kind":"waveform","ids":["so_1"]}"#).await;
    tell(&mut socket, 44, "library.changed", "{}").await;
    page_again(&mut updates).await;
    reply(question, "200 OK", "", PENDING).await;
    segno.answer_waveform(&computed(0.5)).await;
    assert_eq!(bar(reading).await, 0.5);
}

/// `media.ready` does not come for a song that cannot be decoded, nor when Segno was done just before it noted who waits.
#[tokio::test]
async fn who_waits_for_a_waveform_asks_again_after_any_change() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let same = r#"{"generation":"g_1"}"#;
    tell(&mut socket, 43, "library.changed", same).await;
    page_again(&mut updates).await;

    let reading = client.library().waveform("so_1");
    segno.answer_waveform(PENDING).await;
    segno.asks_for_no_waveform().await;
    tell(&mut socket, 44, "library.changed", same).await;
    // An outage does not end the waiting.
    reply(segno.waveform().await.0, "503 No", "", "").await;
    segno.asks_for_no_waveform().await;
    tell(&mut socket, 45, "library.changed", same).await;
    segno.answer_waveform(MISSING).await;
    assert_eq!(within(reading).await, Ok(None));

    let reading = client.library().waveform("so_1");
    segno.answer_waveform(PENDING).await;
    segno.asks_for_no_waveform().await;
    tell(&mut socket, 46, "library.changed", same).await;
    segno.answer_waveform(&computed(0.5)).await;
    assert_eq!(bar(reading).await, 0.5);
}

#[tokio::test]
async fn who_waits_for_a_waveform_asks_again_after_an_outage() {
    for resync in [false, true] {
        let (segno, client, mut updates) = Segno::start().await;
        let mut socket = segno.online(&mut updates).await;
        let reading = client.library().waveform("so_1");
        segno.answer_waveform(PENDING).await;
        segno.asks_for_no_waveform().await;
        if resync {
            tell(&mut socket, 43, "resync", r#"{"reason":"gap"}"#).await;
        } else {
            drop(socket);
            socket = segno.accept().await.0;
            socket.send(Message::text(HELLO)).await.unwrap();
        }
        segno.answer_waveform(&computed(0.5)).await;
        assert_eq!(bar(reading).await, 0.5);
    }
}

/// `library.changed` also comes for every play and rating.
#[tokio::test]
async fn waveforms_are_forgotten_only_with_a_new_generation() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let mut change = async |id: u64, kind: &str, data: &str| {
        tell(&mut socket, id, kind, data).await;
        page_again(&mut updates).await;
    };
    change(43, "library.changed", r#"{"generation":"g_1"}"#).await;
    let first = client.library().waveform("so_1");
    segno.answer_waveform(&computed(0.25)).await;
    assert_eq!(bar(first).await, 0.25);

    change(44, "library.changed", r#"{"generation":"g_1"}"#).await;
    assert_eq!(bar(client.library().waveform("so_1")).await, 0.25);

    change(45, "library.changed", r#"{"generation":"g_2"}"#).await;
    let second = client.library().waveform("so_1");
    segno.answer_waveform(&computed(0.5)).await;
    assert_eq!(bar(second).await, 0.5);

    change(46, "resync", r#"{"reason":"gap"}"#).await;
    let third = client.library().waveform("so_1");
    let (question, _) = segno.waveform().await;
    // The answer is from before this change, so it is good for this reading only.
    change(47, "library.changed", r#"{"generation":"g_3"}"#).await;
    reply(question, "200 OK", "", &computed(0.75)).await;
    assert_eq!(bar(third).await, 0.75);
    let fourth = client.library().waveform("so_1");
    segno.answer_waveform(&computed(1.0)).await;
    assert_eq!(bar(fourth).await, 1.0);
}

/// Segno has it, and no other event would come.
#[tokio::test]
async fn a_lost_answer_does_not_leave_a_waveform_waiting() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let reading = client.library().waveform("so_1");
    segno.answer_waveform(PENDING).await;
    segno.asks_for_no_waveform().await;
    tell(&mut socket, 43, "media.ready", r#"{"kind":"waveform","ids":["so_1"]}"#).await;
    reply(segno.waveform().await.0, "503 No", "", "").await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    segno.answer_waveform(&computed(0.5)).await;
    assert_eq!(bar(reading).await, 0.5);
}

#[tokio::test]
async fn quitting_ends_the_wait_for_a_waveform() {
    let (segno, client, mut updates) = Segno::start().await;
    let _socket = segno.online(&mut updates).await;
    let reading = client.library().waveform("so_1");
    segno.answer_waveform(PENDING).await;
    segno.asks_for_no_waveform().await;
    drop(client);
    assert_eq!(within(reading).await, Err(ReadError::NoAnswer));
}

#[tokio::test]
async fn a_sign_out_ends_the_wait_for_a_waveform() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let reading = client.library().waveform("so_1");
    segno.answer_waveform(PENDING).await;
    segno.asks_for_no_waveform().await;
    let frame = CloseFrame { code: CloseCode::Policy, reason: "signed out".into() };
    socket.close(Some(frame)).await.unwrap();
    // Without a question: nobody answers one here.
    assert_eq!(within(reading).await, Err(ReadError::Failed));
}

#[tokio::test]
async fn a_waveform_that_cannot_be_had_is_an_error() {
    let (segno, client, mut updates) = Segno::start().await;
    let _socket = segno.online(&mut updates).await;
    for (status, answer, expected) in [
        ("503 No", "", ReadError::NoAnswer),
        ("200 OK", r#"{"items":{}}"#, ReadError::Failed),
        ("200 OK", r#"{"items":{"so_1":{"data":"AAAA"}}}"#, ReadError::Failed),
        ("200 OK", r#"{"items":{"so_1":{"data":"?"}}}"#, ReadError::Failed),
    ] {
        let reading = client.library().waveform("so_1");
        reply(segno.waveform().await.0, status, "", answer).await;
        assert_eq!(within(reading).await, Err(expected), "{answer}");
    }
}

#[tokio::test]
async fn a_dropped_waveform_is_not_asked_for_and_only_four_are_at_once() {
    let (segno, client, mut updates) = Segno::start().await;
    let mut socket = segno.online(&mut updates).await;
    let reading = client.library().waveform("so_1");
    segno.answer_waveform(PENDING).await;
    segno.asks_for_no_waveform().await;
    drop(reading);
    tell(&mut socket, 43, "media.ready", r#"{"kind":"waveform","ids":["so_1"]}"#).await;
    segno.asks_for_no_waveform().await;

    let readings: Vec<_> = (0..5).map(|_| client.library().waveform("so_1")).collect();
    let mut questions = Vec::new();
    for _ in 0..4 {
        questions.push(segno.waveform().await.0);
    }
    segno.asks_for_no_waveform().await;
    for question in questions {
        reply(question, "200 OK", "", &computed(0.5)).await;
    }
    // The fifth finds what the others brought.
    for reading in readings {
        assert_eq!(bar(reading).await, 0.5);
    }
}

/// §6.9: window colours of a cover outside a payload, cached by ETag; absent or unsupported returns `None`.
#[tokio::test]
async fn window_colors_of_a_cover() {
    use segno_client::api::{Rgb, WindowColors, WindowScheme};

    let (segno, client, _updates) = Segno::start().await;
    let path = "covers/cv_1/window-colors";
    let etag = "etag: \"wc1\"\r\n";
    let body = r##"{"algorithm":"segno-window-colors","version":1,"coverId":"cv_1","scheme":"light","ground":"#F3E600","ink":"#191800","accent":"#D51675"}"##;
    let expected = WindowColors {
        scheme: WindowScheme::Light,
        ground: Rgb(0xF3, 0xE6, 0x00),
        ink: Rgb(0x19, 0x18, 0x00),
        accent: Rgb(0xD5, 0x16, 0x75),
    };

    let first = client.library().window_colors("cv_1");
    segno.answer(path, "200 OK", etag, body).await;
    assert_eq!(within(first).await, Ok(Some(expected)));

    let second = client.library().window_colors("cv_1");
    let asked = segno.answer(path, "304 Not Modified", etag, "").await;
    assert!(asked.contains("if-none-match: \"wc1\""), "{asked}");
    assert_eq!(within(second).await, Ok(Some(expected)));

    let missing = client.library().window_colors("cv_missing");
    segno.answer("covers/cv_missing/window-colors", "404 Not Found", "", r#"{"code":"not_found"}"#).await;
    assert_eq!(within(missing).await, Ok(None));

    // Older Segno without the endpoint answers a plain 404.
    let older = client.library().window_colors("cv_old");
    segno.answer("covers/cv_old/window-colors", "404 Not Found", "", "404 page not found\n").await;
    assert_eq!(within(older).await, Ok(None));

    let failed = client.library().window_colors("cv_err");
    segno.answer("covers/cv_err/window-colors", "503 Service Unavailable", "", "").await;
    assert_eq!(within(failed).await, Err(ReadError::NoAnswer));
}

/// Fake player that records every `Command` sent by `driver.rs` and lets tests inject `player::Event`s.
struct FakePlayer {
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
}

impl Player for FakePlayer {
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
}

async fn start_with_player()
-> (Segno, Client, Updates, tokio::sync::mpsc::UnboundedReceiver<Command>, segno_client::client::Tell) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http = Http::new(&listener.local_addr().unwrap().to_string(), &device())
        .unwrap()
        .with_token(Secret::new("tok-1"));
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let (tell_tx, tell_rx) = std::sync::mpsc::channel();
    let (client, updates) = Client::start(http, account(), Arc::new(SystemClock::default()), move |tell| {
        let _ = tell_tx.send(tell);
        Some(Box::new(FakePlayer { commands: cmd_tx }) as Box<dyn Player>)
    })
    .unwrap();
    let tell = tell_rx.recv().unwrap();
    (Segno { listener, silent: Mutex::default() }, client, updates, cmd_rx, tell)
}

async fn next_command(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Command>) -> Command {
    loop {
        match within(rx.recv()).await.unwrap() {
            Command::Volume { .. } => {}
            cmd => return cmd,
        }
    }
}

async fn next_post_command(segno: &Segno) -> (TcpStream, serde_json::Value) {
    loop {
        let mut socket = segno.connection().await;
        let mut request = Vec::new();
        loop {
            assert!(within(socket.read_buf(&mut request)).await.unwrap() > 0);
            let text = String::from_utf8_lossy(&request);
            let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
            let len = head
                .to_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length: ")?.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= len {
                if head.starts_with("POST /api/v1/live/command ") {
                    let json: serde_json::Value = serde_json::from_str(&body[..len]).unwrap();
                    return (socket, json);
                }
                reply(socket, "503 No", "", "").await;
                break;
            }
        }
    }
}

fn live_json_active(
    rev: u64,
    song_id: &str,
    entries: &str,
    state: &str,
    repeat: &str,
    active: bool,
) -> String {
    let ap = if active {
        r#"{"deviceId":"d","deviceName":"PC","expiresAt":"2026-12-22T04:01:10.000Z","activationKind":"play"}"#
    } else {
        "null"
    };
    format!(
        r#"{{"liveRevision":{rev},"serverTime":"2026-12-22T04:00:00.100Z",
        "queue":{{"id":"q_1","itemsVersion":{rev},"entries":{entries},
        "playback":{{"entryId":"e_1","songId":"{song_id}","index":0,"positionMs":0,"playInstanceId":"pi_{rev}"}},
        "positionMsAt":0,"state":"{state}","repeat":"{repeat}","version":{rev},
        "now":{{"songId":"{song_id}","title":"Track","artistName":"Miles","albumId":"al_1","albumName":"Kind","durationMs":60000}}}},
        "activePlayer":{ap},"devices":[]}}"#
    )
}

/// I1 + M1: Headphone PauseHere stops immediately (no FadeOut) and ordinary Play recovers cleanly.
#[tokio::test]
async fn headphone_pause_here_stops_immediately_and_ordinary_play_recovers() {
    let (segno, client, mut updates, mut cmds, _tell) = start_with_player().await;
    let mut socket = segno.online(&mut updates).await;
    let entries = r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"}]"#;
    let playing = live_json_active(43, "so_1", entries, "playing", "off", true);
    let q_songs = r#"{"id":"q_1","itemsVersion":43,"entries":[{"entryId":"e_1","songId":"so_1","albumId":"al_1"}],
        "playback":{"entryId":"e_1","songId":"so_1","index":0,"positionMs":0,"playInstanceId":"pi_43"},
        "positionMsAt":0,"state":"playing","version":43,
        "songs":{"so_1":{"id":"so_1","title":"One","durationMs":60000,"replayGain":{"trackGainDb":-3.5}}}}"#;
    // Start active playback here.
    socket
        .send(Message::text(format!(
            r#"{{"id":"43","type":"live.updated","serverTime":"2026-12-22T04:00:00.200Z","data":{{"liveRevision":43,"serverTime":"2026-12-22T04:00:00.200Z","live":{playing}}}}}"#
        )))
        .await
        .unwrap();
    segno.answer("queues/q_1?include=songs", "200 OK", "", q_songs).await;
    let Command::Load { current, .. } = next_command(&mut cmds).await else { panic!("expected Load") };
    // I3: First song received real ReplayGain (-3.5 dB) instead of -9.0 dB fallback!
    assert!((current.gain_db - (-3.5)).abs() < 0.01, "gain was {}", current.gain_db);

    // Unplug headphones -> PauseHere -> immediate Stop (not FadeOut) + pause command.
    client.press(Press::PauseHere);
    assert!(matches!(next_command(&mut cmds).await, Command::Stop));
    let (s, body) = next_post_command(&segno).await;
    assert_eq!(body["action"], "pause");
    let paused = live_json_active(44, "so_1", entries, "paused", "off", false);
    reply(s, "200 OK", "", &format!(r#"{{"live":{paused}}}"#)).await;

    // Reconnect headphones and press ordinary Play -> clears inhibition and starts playback cleanly!
    client.press(Press::Play);
    let (s, body) = next_post_command(&segno).await;
    assert_eq!(body["action"], "play");
    let playing2 = live_json_active(45, "so_1", entries, "playing", "off", true);
    reply(s, "200 OK", "", &format!(r#"{{"live":{playing2}}}"#)).await;
    assert!(matches!(next_command(&mut cmds).await, Command::Load { .. }));
}

/// I4: Adding to a new account with no live queue creates a queue first, then appends.
#[tokio::test]
async fn adding_without_live_queue_creates_one_first() {
    let (segno, client, mut updates) = Segno::start().await;
    let (mut socket, _) = segno.accept().await;
    socket.send(Message::text(HELLO)).await.unwrap();
    let empty_live = r#"{"id":"42","type":"live.updated","serverTime":"2026-12-22T04:00:00.100Z",
        "data":{"liveRevision":42,"serverTime":"2026-12-22T04:00:00.100Z",
        "live":{"liveRevision":42,"serverTime":"2026-12-22T04:00:00.100Z","queue":null,"activePlayer":null,"devices":[]}}}"#;
    socket.send(Message::text(empty_live)).await.unwrap();
    assert!(matches!(next(&mut updates).await, Update::Connection(Connection::Online)));
    assert!(matches!(next(&mut updates).await, Update::Live { .. }));

    let pid = client.press(Press::Edit(Edit::Append(Songs::Ids(vec!["so_1".into()]))));
    let (s1, cmd1) = next_post_command(&segno).await;
    assert_eq!(cmd1["action"], "new_queue");
    let created = r#"{"live":{"liveRevision":43,"serverTime":"2026-12-22T04:00:00.200Z",
        "queue":{"id":"q_new","itemsVersion":1,"entries":[],"playback":null,"positionMsAt":0,"state":"paused","version":1},
        "activePlayer":null,"devices":[]}}"#;
    reply(s1, "200 OK", "", created).await;

    let (s2, cmd2) = next_post_command(&segno).await;
    assert_eq!(cmd2["action"], "edit_insert");
    assert_eq!(cmd2["songIds"], serde_json::json!(["so_1"]));
    reply(s2, "200 OK", "", r#"{"liveRevision":44}"#).await;
    loop {
        if let Update::Pressed { id, outcome } = next(&mut updates).await {
            assert_eq!((id, outcome), (pid, segno_client::machine::lane::Outcome::Done));
            break;
        }
    }
}

/// I7: 401 during album lookup completes the waiting press with GivenUp (never lost).
#[tokio::test]
async fn unauthorized_album_add_completes_press_outcome() {
    let (segno, client, mut updates) = Segno::start().await;
    let _socket = segno.online(&mut updates).await;
    let pid = client.press(Press::Edit(Edit::Append(Songs::Album("al_1".into()))));
    segno.answer("albums/al_1?include=songs", "401 Unauthorized", "", REFUSED).await;
    let mut got_press = false;
    let mut got_signed_out = false;
    while !got_press || !got_signed_out {
        match next(&mut updates).await {
            Update::Pressed { id, outcome } if id == pid => {
                assert_eq!(outcome, segno_client::machine::lane::Outcome::GivenUp);
                got_press = true;
            }
            Update::Connection(Connection::SignedOut) => got_signed_out = true,
            _ => {}
        }
    }
}

/// I8: Rapid Pause then Play are serialized so Play cannot overtake Pause.
#[tokio::test]
async fn pause_and_play_are_serialized() {
    let (segno, client, mut updates) = Segno::start().await;
    let _socket = segno.online(&mut updates).await;
    client.press(Press::Pause);
    client.press(Press::Play);
    let (s1, cmd1) = next_post_command(&segno).await;
    assert_eq!(cmd1["action"], "pause");
    // Play must not be sent until Pause finishes.
    assert!(tokio::time::timeout(Duration::from_millis(80), next_post_command(&segno)).await.is_err());
    reply(s1, "200 OK", "", r#"{"liveRevision":43}"#).await;
    let (s2, cmd2) = next_post_command(&segno).await;
    assert_eq!(cmd2["action"], "play");
    reply(s2, "200 OK", "", r#"{"liveRevision":44}"#).await;
}

/// I9 + I10: Buffering recovery republishes running anchor; Repeat One unplayable single track pauses cleanly.
#[tokio::test]
async fn buffering_recovery_and_repeat_one_unplayable() {
    let (segno, _client, mut updates, mut cmds, tell) = start_with_player().await;
    let mut socket = segno.online(&mut updates).await;
    let entries = r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"}]"#;
    let q_songs = r#"{"id":"q_1","itemsVersion":43,"entries":[{"entryId":"e_1","songId":"so_1","albumId":"al_1"}],
        "playback":{"entryId":"e_1","songId":"so_1","index":0,"positionMs":0,"playInstanceId":"pi_43"},
        "positionMsAt":0,"state":"playing","repeat":"one","version":43,
        "songs":{"so_1":{"id":"so_1","title":"One","durationMs":60000}}}"#;
    let playing = live_json_active(43, "so_1", entries, "playing", "one", true);
    socket
        .send(Message::text(format!(
            r#"{{"id":"43","type":"live.updated","serverTime":"2026-12-22T04:00:00.200Z","data":{{"liveRevision":43,"serverTime":"2026-12-22T04:00:00.200Z","live":{playing}}}}}"#
        )))
        .await
        .unwrap();
    segno.answer("queues/q_1?include=songs", "200 OK", "", q_songs).await;
    let Command::Load { current, .. } = next_command(&mut cmds).await else { panic!("expected Load") };
    let start = current.start;
    tell(segno_client::player::Event::Sounding(start));
    tell(segno_client::player::Event::Waiting(start));
    loop {
        if let Update::Live { here: Some(h), .. } = next(&mut updates).await
            && !h.place.running
        {
            break;
        }
    }
    // I9: Place after Waiting republishes a running anchor.
    tell(segno_client::player::Event::Place { start, ms: 5_000 });
    loop {
        if let Update::Live { here: Some(h), .. } = next(&mut updates).await
            && h.place.running
            && h.place.position_ms == 5_000
        {
            break;
        }
    }
    // I10: Unplayable single track with Repeat One emits PlaybackFailed(Unplayable) and sends Pause.
    tell(segno_client::player::Event::Failed {
        start,
        ms: 5_000,
        reason: segno_client::player::Reason::Unplayable,
    });
    let (s, body) = next_post_command(&segno).await;
    assert_eq!(body["action"], "pause");
    let paused = live_json_active(44, "so_1", entries, "paused", "one", false);
    reply(s, "200 OK", "", &format!(r#"{{"live":{paused}}}"#)).await;
    loop {
        if let Update::Notice(segno_client::machine::lane::Notice::PlaybackFailed(
            segno_client::player::Reason::Unplayable,
        )) = next(&mut updates).await
        {
            break;
        }
    }
}

/// I2: Gapless `Advanced(A, B)` racing with `SetNext(C)` reconciles cleanly and loads C.
#[tokio::test]
async fn gapless_advance_racing_set_next_reconciles() {
    let (segno, _client, mut updates, mut cmds, tell) = start_with_player().await;
    let mut socket = segno.online(&mut updates).await;
    let entries_ab = r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"},{"entryId":"e_2","songId":"so_2","albumId":"al_1"}]"#;
    let q_songs_ab = r#"{"id":"q_1","itemsVersion":43,"entries":[{"entryId":"e_1","songId":"so_1","albumId":"al_1"},{"entryId":"e_2","songId":"so_2","albumId":"al_1"}],
        "playback":{"entryId":"e_1","songId":"so_1","index":0,"positionMs":0,"playInstanceId":"pi_43"},
        "positionMsAt":0,"state":"playing","version":43,
        "songs":{"so_1":{"id":"so_1","title":"A","durationMs":60000},"so_2":{"id":"so_2","title":"B","durationMs":60000}}}"#;
    let live_ab = live_json_active(43, "so_1", entries_ab, "playing", "off", true);
    socket
        .send(Message::text(format!(
            r#"{{"id":"43","type":"live.updated","serverTime":"2026-12-22T04:00:00.200Z","data":{{"liveRevision":43,"serverTime":"2026-12-22T04:00:00.200Z","live":{live_ab}}}}}"#
        )))
        .await
        .unwrap();
    segno.answer("queues/q_1?include=songs", "200 OK", "", q_songs_ab).await;
    let Command::Load { current, next: Some(next_b), .. } = next_command(&mut cmds).await else {
        panic!("expected Load with next B")
    };
    let (start_a, start_b) = (current.start, next_b.start);

    // Replace B with C in the queue while A is ending.
    let entries_ac = r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"},{"entryId":"e_3","songId":"so_3","albumId":"al_1"}]"#;
    let live_ac = live_json_active(44, "so_1", entries_ac, "playing", "off", true);
    socket
        .send(Message::text(format!(
            r#"{{"id":"44","type":"live.updated","serverTime":"2026-12-22T04:00:00.300Z","data":{{"liveRevision":44,"serverTime":"2026-12-22T04:00:00.300Z","live":{live_ac}}}}}"#
        )))
        .await
        .unwrap();
    let Command::SetNext(Some(next_c)) = next_command(&mut cmds).await else { panic!("expected SetNext(C)") };
    assert_eq!(next_c.media.song(), Some("so_3"));
    // mpv reports Advanced(A, B) BEFORE acknowledging SetNext(C)!
    tell(segno_client::player::Event::Advanced { from: start_a, to: start_b });
    tell(segno_client::player::Event::NextIs(Some(next_c.start)));
    // Driver reconciles with core (which advances to e_3/so_3) and loads C instead of staying stuck on B!
    let Command::Load { current: loaded_c, .. } = next_command(&mut cmds).await else {
        panic!("expected reconciling Load(C)")
    };
    assert_eq!(loaded_c.media.song(), Some("so_3"));
}

/// R2 I4: Failed implicit NewQueue fails ready queued edits once instead of looping forever.
#[tokio::test]
async fn failed_queue_creation_does_not_retry_forever() {
    let (segno, client, mut updates) = Segno::start().await;
    let (mut socket, _) = segno.accept().await;
    socket.send(Message::text(HELLO)).await.unwrap();
    let empty_live = r#"{"id":"42","type":"live.updated","serverTime":"2026-12-22T04:00:00.100Z",
        "data":{"liveRevision":42,"serverTime":"2026-12-22T04:00:00.100Z",
        "live":{"liveRevision":42,"serverTime":"2026-12-22T04:00:00.100Z","queue":null,"activePlayer":null,"devices":[]}}}"#;
    socket.send(Message::text(empty_live)).await.unwrap();
    assert!(matches!(next(&mut updates).await, Update::Connection(Connection::Online)));
    assert!(matches!(next(&mut updates).await, Update::Live { .. }));

    let pid = client.press(Press::Edit(Edit::Append(Songs::Ids(vec!["so_1".into()]))));
    let (s1, cmd1) = next_post_command(&segno).await;
    assert_eq!(cmd1["action"], "new_queue");
    reply(s1, "503 Service Unavailable", "", r#"{"code":"unavailable"}"#).await;

    loop {
        if let Update::Pressed { id, outcome } = next(&mut updates).await {
            assert_eq!((id, outcome), (pid, segno_client::machine::lane::Outcome::Failed));
            break;
        }
    }
    // Must not keep retrying new_queue!
    assert!(tokio::time::timeout(Duration::from_millis(100), next_post_command(&segno)).await.is_err());
}

/// R2 I7: Explicit sleep() clears queued commands so they are not sent after the in-flight response arrives.
#[tokio::test]
async fn explicit_sleep_cancels_queued_commands() {
    let (segno, client, mut updates) = Segno::start().await;
    let _socket = segno.online(&mut updates).await;
    let first = client.press(Press::Shuffle(true));
    let (s1, cmd1) = next_post_command(&segno).await;
    assert_eq!(cmd1["action"], "set_shuffle");

    let second = client.press(Press::Edit(Edit::Append(Songs::Ids(vec!["so_9".into()]))));
    assert!(client.sleep(Duration::from_secs(2)));

    // Release the first HTTP response — the queued addition must NOT be submitted.
    reply(s1, "200 OK", "", r#"{"liveRevision":43}"#).await;
    assert!(tokio::time::timeout(Duration::from_millis(100), next_post_command(&segno)).await.is_err());

    let mut seen_first = false;
    let mut seen_second = false;
    while !seen_first || !seen_second {
        if let Update::Pressed { id, outcome } = next(&mut updates).await {
            if id == first {
                assert_eq!(outcome, segno_client::machine::lane::Outcome::GivenUp);
                seen_first = true;
            } else if id == second {
                assert_eq!(outcome, segno_client::machine::lane::Outcome::GivenUp);
                seen_second = true;
            }
        }
    }
}

/// R2 I3: Starting cached track B cancels any pending deferred load for uncached track A.
#[tokio::test]
async fn superseded_uncached_load_is_cancelled() {
    let (segno, _client, mut updates, mut cmds, _tell) = start_with_player().await;
    let mut socket = segno.online(&mut updates).await;

    // Seed song cache with so_2 first via an initial queue fetch.
    let entries_b = r#"[{"entryId":"e_2","songId":"so_2","albumId":"al_1"}]"#;
    let live_b_paused = live_json_active(43, "so_2", entries_b, "paused", "off", false);
    let q_songs_b = r#"{"id":"q_1","itemsVersion":43,"entries":[{"entryId":"e_2","songId":"so_2","albumId":"al_1"}],
        "playback":{"entryId":"e_2","songId":"so_2","index":0,"positionMs":0,"playInstanceId":"pi_43"},
        "positionMsAt":0,"state":"paused","version":43,
        "songs":{"so_2":{"id":"so_2","title":"B","durationMs":60000,"replayGain":{"trackGainDb":-2.0}}}}"#;
    socket
        .send(Message::text(format!(
            r#"{{"id":"43","type":"live.updated","serverTime":"2026-12-22T04:00:00.200Z","data":{{"liveRevision":43,"serverTime":"2026-12-22T04:00:00.200Z","live":{live_b_paused}}}}}"#
        )))
        .await
        .unwrap();
    segno.answer("queues/q_1?include=songs", "200 OK", "", q_songs_b).await;
    loop {
        if matches!(next(&mut updates).await, Update::Songs { .. }) {
            break;
        }
    }

    // Now start uncached so_1 (deferred pending_load while songs?ids=so_1 is in flight).
    let entries_ab = r#"[{"entryId":"e_1","songId":"so_1","albumId":"al_1"},{"entryId":"e_2","songId":"so_2","albumId":"al_1"}]"#;
    let live_a_playing = live_json_active(44, "so_1", entries_ab, "playing", "off", true);
    socket
        .send(Message::text(format!(
            r#"{{"id":"44","type":"live.updated","serverTime":"2026-12-22T04:00:00.300Z","data":{{"liveRevision":44,"serverTime":"2026-12-22T04:00:00.300Z","live":{live_a_playing}}}}}"#
        )))
        .await
        .unwrap();
    let (songs_req, _) = segno.asked("songs?ids=so_1").await;

    // Before so_1 metadata arrives, jump to already-cached so_2!
    let live_b_playing = r#"{"liveRevision":45,"serverTime":"2026-12-22T04:00:00.400Z",
        "queue":{"id":"q_1","itemsVersion":44,"entries":[{"entryId":"e_1","songId":"so_1","albumId":"al_1"},{"entryId":"e_2","songId":"so_2","albumId":"al_1"}],
        "playback":{"entryId":"e_2","songId":"so_2","index":1,"positionMs":0,"playInstanceId":"pi_45"},
        "positionMsAt":0,"state":"playing","repeat":"off","version":45,
        "now":{"songId":"so_2","title":"B","artistName":"Miles","albumId":"al_1","albumName":"Kind","durationMs":60000}},
        "activePlayer":{"deviceId":"d","deviceName":"PC","expiresAt":"2026-12-22T04:01:10.000Z","activationKind":"play"},"devices":[]}"#;
    socket
        .send(Message::text(format!(
            r#"{{"id":"45","type":"live.updated","serverTime":"2026-12-22T04:00:00.400Z","data":{{"liveRevision":45,"serverTime":"2026-12-22T04:00:00.400Z","live":{live_b_playing}}}}}"#
        )))
        .await
        .unwrap();
    let Command::Load { current, .. } = next_command(&mut cmds).await else {
        panic!("expected immediate Load(so_2)")
    };
    assert_eq!(current.media.song(), Some("so_2"));

    // Now so_1 metadata arrives — must NOT issue a superseded Load(so_1)!
    let body = r#"{"items":[{"id":"so_1","title":"A","durationMs":60000}]}"#;
    reply(songs_req, "200 OK", "", body).await;
    assert!(tokio::time::timeout(Duration::from_millis(120), next_command(&mut cmds)).await.is_err());
}
