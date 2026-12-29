//! Sign-in and sign-out over a real socket.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};

use segno_client::{
    device::{Device, DeviceKind},
    http::{Error, Http},
    secret::Secret,
    session::{SignInError, SignedOut, sign_in, sign_out},
};

const LOGIN: &str = r#"{"token":"tok-1","user":{"id":"u_1","name":"alice","isAdmin":true},
    "device":{"id":"d-1","name":"PC","new":1},"server":{"id":"s-1","name":"Living room"}}"#;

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

/// Answers each connection with the next answer. Gives the address and the requests as they came.
fn server(answers: Vec<String>) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (sender, requests) = mpsc::channel();
    thread::spawn(move || {
        for answer in answers {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                let read = socket.read(&mut chunk).unwrap();
                request.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&request);
                let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                let length = head.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                });
                if body.len() >= length.unwrap_or(0) {
                    break;
                }
            }
            sender.send(String::from_utf8(request).unwrap()).unwrap();
            socket.write_all(answer.as_bytes()).unwrap();
        }
    });
    (address, requests)
}

fn answer(status: &str, headers: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{headers}Connection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

async fn sign_in_at(address: &str) -> Result<segno_client::session::Session, SignInError> {
    sign_in(address, "alice", &Secret::new("pass word"), &device()).await
}

const HEALTH_OK: &str = r#"{"status":"ok","apiVersions":[2]}"#;

#[tokio::test]
async fn sign_in_gives_the_session() {
    let (address, requests) = server(vec![answer("200 OK", "", HEALTH_OK), answer("200 OK", "", LOGIN)]);
    let session = sign_in_at(&address).await.unwrap();
    assert_eq!(session.address, format!("http://{address}"));
    assert_eq!(
        (session.token.reveal(), session.server_id.as_str(), session.device_id.as_str()),
        ("tok-1", "s-1", "d-1")
    );

    assert!(requests.recv().unwrap().starts_with("GET /api/v1/health "));
    let request = requests.recv().unwrap();
    assert!(request.starts_with("POST /api/v1/auth/login "));
    assert!(request.to_lowercase().contains("segno-device: installid=install-1; name=pc; platform=linux;"));
    assert!(
        request.contains(r#"{"username":"alice","password":"pass word","device":{"id":"install-1"}}"#),
        "{request}"
    );
}

/// Segno keeps a device id for one account only (§3.1).
#[tokio::test]
async fn a_second_account_signs_in_with_an_id_of_its_own() {
    let taken = answer("400 Bad Request", "", r#"{"status":400,"code":"invalid_request"}"#);
    let (address, requests) =
        server(vec![answer("200 OK", "", HEALTH_OK), taken.clone(), answer("200 OK", "", LOGIN)]);
    assert!(sign_in_at(&address).await.is_ok());
    assert!(requests.recv().unwrap().starts_with("GET /api/v1/health "));
    assert!(requests.recv().unwrap().contains(r#""device":{"id":"install-1"}"#));
    assert!(requests.recv().unwrap().contains(r#""device":{"id":"install-1-"#));

    let (address, _requests) =
        server(vec![answer("200 OK", "", HEALTH_OK), taken.clone(), taken, answer("200 OK", "", HEALTH_OK)]);
    assert!(matches!(sign_in_at(&address).await, Err(SignInError::Failed(Error::Refused { .. }))));
}

#[tokio::test]
async fn sign_in_says_what_is_wrong() {
    let wrong = r#"{"status":401,"code":"unauthorized"}"#;
    let often = r#"{"status":429,"code":"rate_limited"}"#;
    let cases = [
        (answer("401 Unauthorized", "", wrong), SignInError::Credentials),
        (
            answer("401 Unauthorized", "WWW-Authenticate: Basic\r\n", "<html>a proxy</html>"),
            SignInError::NotSegno,
        ),
        (answer("429 Too Many Requests", "Retry-After: 540\r\n", often), SignInError::TooManyAttempts),
        (answer("200 OK", "", "<html>a router</html>"), SignInError::NotSegno),
        (answer("404 Not Found", "", "no"), SignInError::NotSegno),
    ];
    for (ans, expected) in cases {
        let (address, _requests) =
            server(vec![answer("404 Not Found", "", ""), ans, answer("404 Not Found", "", "")]);
        assert_eq!(sign_in_at(&address).await, Err(expected));
    }
    assert_eq!(sign_in_at("ftp://segno").await, Err(SignInError::Address));
    let refused = sign_in_at("127.0.0.1:1").await;
    assert_eq!(refused, Err(SignInError::Failed(Error::NoAnswer("cannot connect".into()))));
}

/// REQ-SES-09: upfront GET /health rejects incompatible API versions before sending credentials.
#[tokio::test]
async fn sign_in_says_when_the_versions_do_not_fit() {
    for (versions, expected) in [
        (r#""apiVersions":[3,4]"#, SignInError::AppTooOld),
        (r#""apiVersions":[1]"#, SignInError::ServerTooOld),
    ] {
        let (address, requests) = server(vec![answer("200 OK", "", &format!("{{{versions}}}"))]);
        assert_eq!(sign_in_at(&address).await, Err(expected));
        assert!(requests.recv().unwrap().starts_with("GET /api/v1/health "));
        assert!(requests.try_recv().is_err(), "incompatible server must not receive credentials");
    }
    let refused = || answer("404 Not Found", "", r#"{"status":404,"code":"not_found"}"#);
    for (versions, expected) in
        [(r#""apiVersions":[2]"#, SignInError::NotSegno), (r#""status":"ok""#, SignInError::NotSegno)]
    {
        let (address, requests) = server(vec![
            answer("200 OK", "", &format!("{{{versions}}}")),
            refused(),
            answer("200 OK", "", &format!("{{{versions}}}")),
        ]);
        assert_eq!(sign_in_at(&address).await, Err(expected));
        assert!(requests.recv().unwrap().starts_with("GET /api/v1/health "));
        assert!(requests.recv().unwrap().starts_with("POST /api/v1/auth/login "));
    }
    let wrong = answer("401 Unauthorized", "", r#"{"status":401,"code":"unauthorized"}"#);
    let (address, requests) = server(vec![answer("200 OK", "", HEALTH_OK), wrong]);
    assert_eq!(sign_in_at(&address).await, Err(SignInError::Credentials));
    assert_eq!(requests.iter().count(), 2);
}

/// REQ-SEC-01: neither the password nor the token goes where a redirect points.
#[tokio::test]
async fn redirects_are_not_followed() {
    let (elsewhere, elsewhere_requests) = server(vec![answer("204 No Content", "", "")]);
    let to = format!("Location: http://{elsewhere}/api/v1/auth/logout\r\n");
    let (address, _requests) = server(vec![answer("307 Temporary Redirect", &to, "")]);
    let http = Http::new(&address, &device()).unwrap().with_token(Secret::new("tok-1"));
    assert_eq!(sign_out(&http).await, SignedOut::MayStillBeValid);
    assert!(elsewhere_requests.try_recv().is_err());
}

#[tokio::test]
async fn sign_out_revokes_the_token() {
    let gone = answer("401 Unauthorized", "", r#"{"status":401,"code":"unauthorized"}"#);
    let proxy = answer("401 Unauthorized", "", "");
    let (address, requests) = server(vec![answer("204 No Content", "", ""), gone, proxy]);
    let http = Http::new(&address, &device()).unwrap().with_token(Secret::new("tok-1"));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked);
    assert!(requests.recv().unwrap().to_lowercase().contains("authorization: bearer tok-1\r\n"));
    assert_eq!(sign_out(&http).await, SignedOut::Revoked, "a token Segno does not know is gone too");
    assert_eq!(sign_out(&http).await, SignedOut::MayStillBeValid, "Segno never heard of it");

    let nobody = Http::new("127.0.0.1:1", &device()).unwrap().with_token(Secret::new("tok-1"));
    assert_eq!(sign_out(&nobody).await, SignedOut::MayStillBeValid);
}

/// REQ-SEC-02.
#[tokio::test]
async fn secrets_are_never_printed() {
    let (address, _requests) = server(vec![answer("200 OK", "", HEALTH_OK), answer("200 OK", "", LOGIN)]);
    let session = sign_in_at(&address).await.unwrap();
    let http = Http::new(&address, &device()).unwrap().with_token(session.token.clone());
    let printed = format!("{session:?} {http:?} {} {:?}", session.token, Secret::new("pass word"));
    assert!(!printed.contains("tok-1") && !printed.contains("pass word"), "{printed}");
}

#[tokio::test]
async fn an_unchanged_answer_keeps_its_etag() {
    let same = answer("304 Not Modified", "ETag: \"1\"\r\n", "");
    let (address, requests) = server(vec![answer("200 OK", "ETag: \"1\"\r\n", "[7]"), same]);
    let http = Http::new(&address, &device()).unwrap();
    let mut etag = None;
    let path = "queues?station=all";
    assert_eq!(http.get_changed::<Vec<u8>>(path, &mut etag).await, Ok(Some(vec![7])));
    assert_eq!(http.get_changed::<Vec<u8>>(path, &mut etag).await, Ok(None));
    assert_eq!(etag.as_deref(), Some("\"1\""));
    assert!(requests.recv().unwrap().starts_with("GET /api/v1/queues?station=all "));
    assert!(requests.recv().unwrap().to_lowercase().contains("if-none-match: \"1\"\r\n"));
}
