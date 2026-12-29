//! Requests to Segno (§2). The only place that knows status numbers, and the only one that sends the token.

use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use reqwest::{Method, StatusCode, Url, header};
use segno_core::api::ApiError;
use serde::{Deserialize, de::DeserializeOwned};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{handshake, protocol::Role},
};

use crate::{device::Device, secret::Secret};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'~');

/// Encodes one API path segment so server-supplied ids cannot traverse paths or inject queries.
pub(crate) fn segment(value: &str) -> String {
    utf8_percent_encode(value, PATH_SEGMENT).to_string()
}

/// Segno's stable error codes that the core acts on (§2.3). Any other code is `Other`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Code {
    InvalidRequest,
    Unauthorized,
    NotFound,
    NothingToPlay,
    VersionConflict,
    IndexMismatch,
    NotActive,
    LeaseLost,
    NoPlayer,
    DeviceOffline,
    SingleRelease,
    CursorExpired,
    UnknownItems,
    Unavailable,
    EmptyQueue,
    EndOfQueue,
    NotStation,
    CannotPlay,
    RateLimited,
    Other(String),
}

impl Code {
    fn new(status: StatusCode, code: &str) -> Self {
        match code {
            "invalid_request" => Self::InvalidRequest,
            "unauthorized" if status == StatusCode::UNAUTHORIZED => Self::Unauthorized,
            "not_found" => Self::NotFound,
            "nothing_to_play" => Self::NothingToPlay,
            "version_conflict" => Self::VersionConflict,
            "index_mismatch" => Self::IndexMismatch,
            "not_active" => Self::NotActive,
            "lease_lost" => Self::LeaseLost,
            "no_player" => Self::NoPlayer,
            "device_offline" => Self::DeviceOffline,
            "single_release" => Self::SingleRelease,
            "cursor_expired" => Self::CursorExpired,
            "unknown_items" => Self::UnknownItems,
            "unavailable" => Self::Unavailable,
            "empty_queue" => Self::EmptyQueue,
            "end_of_queue" => Self::EndOfQueue,
            "not_station" => Self::NotStation,
            "cannot_play" => Self::CannotPlay,
            "rate_limited" => Self::RateLimited,
            // An answer without Segno's body, for example from a proxy, and the 412 of §2.3.
            _ => match status {
                StatusCode::TOO_MANY_REQUESTS => Self::RateLimited,
                StatusCode::PRECONDITION_FAILED => Self::VersionConflict,
                status if status.is_server_error() => Self::Unavailable,
                status => {
                    Self::Other(if code.is_empty() { status.as_u16().to_string() } else { code.into() })
                }
            },
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::Unauthorized => "unauthorized",
            Self::NotFound => "not_found",
            Self::NothingToPlay => "nothing_to_play",
            Self::VersionConflict => "version_conflict",
            Self::IndexMismatch => "index_mismatch",
            Self::NotActive => "not_active",
            Self::LeaseLost => "lease_lost",
            Self::NoPlayer => "no_player",
            Self::DeviceOffline => "device_offline",
            Self::SingleRelease => "single_release",
            Self::CursorExpired => "cursor_expired",
            Self::UnknownItems => "unknown_items",
            Self::Unavailable => "unavailable",
            Self::EmptyQueue => "empty_queue",
            Self::EndOfQueue => "end_of_queue",
            Self::NotStation => "not_station",
            Self::CannotPlay => "cannot_play",
            Self::RateLimited => "rate_limited",
            Self::Other(code) => code.as_str(),
        }
    }
}

/// Why a request failed. The texts are for the log; they hold no address, token or body.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    /// No answer: Segno may or may not have carried the request out.
    #[error("no answer from Segno: {0}")]
    NoAnswer(String),
    #[error("Segno refused: {code:?}")]
    Refused {
        code: Code,
        /// The members of the problem, if any.
        problem: serde_json::Value,
    },
    /// A 401 without Segno's code, for example from a proxy with a sign-in of its own. Segno did not get the request, so
    /// this says nothing about the token (REQ-SES-04).
    #[error("a 401 that is not from Segno")]
    NotSegno,
    /// An answer that is not what the contract says, so probably not Segno.
    #[error("unexpected answer: {0}")]
    Unexpected(String),
}

impl Error {
    pub fn code(&self) -> Option<&Code> {
        match self {
            Self::Refused { code, .. } => Some(code),
            _ => None,
        }
    }

    pub(crate) fn to_api_error(&self) -> ApiError {
        match self {
            Self::NoAnswer(_) | Self::NotSegno | Self::Unexpected(_) => ApiError::Network,
            Self::Refused { code: Code::Unauthorized, .. } => ApiError::Unauthorized,
            Self::Refused { code: Code::NotActive | Code::LeaseLost, .. } => ApiError::NotActive,
            Self::Refused { code: Code::VersionConflict, .. } => {
                ApiError::Conflict { message: "version_conflict".into() }
            }
            Self::Refused { code: Code::NotFound, .. } => ApiError::NotFound,
            Self::Refused { code: Code::Unavailable | Code::RateLimited, .. } => ApiError::Network,
            Self::Refused { code, .. } => ApiError::BadRequest { message: code.as_str().to_owned() },
        }
    }
}

/// The bytes of a song, from some place on.
pub(crate) struct SongBytes {
    pub body: reqwest::Response,
    pub tag: Option<String>,
    /// Of the whole file.
    pub size: Option<u64>,
}

/// A server address that is no http or https address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a server address")]
pub struct BadAddress;

/// Segno at one address, for one device. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Http {
    client: reqwest::Client,
    /// For what stays open: songs and the push channel, which needs HTTP/1.1. Without a time limit for the whole.
    lasting: reqwest::Client,
    base: Url,
    device: String,
    token: Option<Secret>,
    /// Gets Segno's time from every answer (§2).
    times: Option<mpsc::UnboundedSender<u64>>,
}

impl Http {
    /// `address` as a person types it: `music.example:7440` means http.
    pub fn new(address: &str, device: &Device) -> Result<Self, BadAddress> {
        let (client, lasting) = connections().map_err(|_| BadAddress)?;
        Ok(Self {
            client,
            lasting,
            base: parse_address(address)?,
            device: device.header(),
            token: None,
            times: None,
        })
    }

    /// The same with connections of its own. A connection is served by the threads that opened it: it stands still when
    /// they wait, as the app does while it quits, and ends with them.
    pub(crate) fn separate(&self) -> Self {
        let mut http = self.clone();
        if let Ok((client, lasting)) = connections() {
            (http.client, http.lasting) = (client, lasting);
        }
        http
    }

    pub fn with_token(mut self, token: Secret) -> Self {
        self.token = Some(token);
        self
    }

    pub(crate) fn with_times(mut self, times: mpsc::UnboundedSender<u64>) -> Self {
        self.times = Some(times);
        self
    }

    /// From now on this computer is a remote only: it has no player, so Segno must not send music to it.
    pub(crate) fn without_player(mut self) -> Self {
        self.device = Device::without_player(&self.device);
        self
    }

    /// The install ID encoded in `Segno-Device`, used as initial device ID before `hello` confirms it.
    pub(crate) fn install_id(&self) -> String {
        self.device
            .split(';')
            .find_map(|pair| pair.trim().strip_prefix("installId="))
            .map(|raw| percent_decode_str(raw).decode_utf8_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The address in the one form under which settings and tokens are kept.
    pub fn address(&self) -> &str {
        self.base.as_str().trim_end_matches('/')
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        read(self.send(self.request(Method::GET, path)).await?).await
    }

    /// A picture.
    pub(crate) async fn bytes(&self, path: &str) -> Result<bytes::Bytes, Error> {
        self.send(self.request(Method::GET, path)).await?.bytes().await.map_err(no_answer)
    }

    pub(crate) async fn put<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<T, Error> {
        read(self.send(self.request(Method::PUT, path).json(body)).await?).await
    }

    /// The answer when it changed since `etag`, which is then replaced (§2.7).
    pub async fn get_changed<T: DeserializeOwned>(
        &self,
        path: &str,
        etag: &mut Option<String>,
    ) -> Result<Option<T>, Error> {
        let mut request = self.request(Method::GET, path);
        if let Some(etag) = etag.as_deref() {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let answer = self.send(request).await?;
        if answer.status() == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        let new = answer.headers().get(header::ETAG).and_then(|value| value.to_str().ok()).map(str::to_owned);
        let read = read(answer).await?;
        *etag = new;
        Ok(Some(read))
    }

    /// Opens the push channel (§11.1), with the certificates, headers and redirect rule of every other request.
    pub(crate) async fn open_push(
        &self,
        since: Option<&str>,
    ) -> Result<WebSocketStream<reqwest::Upgraded>, Error> {
        let key = handshake::client::generate_key();
        let path = match since {
            Some(since) if !since.is_empty() => format!("events?since={}", segment(since)),
            _ => "events".into(),
        };
        let request = self.request_with(&self.lasting, Method::GET, &path);
        let request = request.header(header::CONNECTION, "Upgrade").header(header::UPGRADE, "websocket");
        let request =
            request.header(header::SEC_WEBSOCKET_VERSION, "13").header(header::SEC_WEBSOCKET_KEY, &key);
        let answer = self.send(request).await?;
        let accepted = answer.headers().get(header::SEC_WEBSOCKET_ACCEPT).map(|value| value.as_bytes());
        let expected = handshake::derive_accept_key(key.as_bytes());
        if answer.status() != StatusCode::SWITCHING_PROTOCOLS || accepted != Some(expected.as_bytes()) {
            return Err(Error::Unexpected("no push channel".into()));
        }
        let socket = answer.upgrade().await.map_err(no_answer)?;
        Ok(WebSocketStream::from_raw_socket(socket, Role::Client, None).await)
    }

    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl serde::Serialize,
    ) -> Result<T, Error> {
        read(self.send(self.request(Method::POST, path).json(body)).await?).await
    }

    pub(crate) async fn patch<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl serde::Serialize,
    ) -> Result<T, Error> {
        read(self.send(self.request(Method::PATCH, path).json(body)).await?).await
    }

    /// Reads a file from byte `at` on. With `tag` only when it is still the same file (§6.2).
    pub(crate) async fn stream(&self, path: &str, at: u64, tag: Option<&str>) -> Result<SongBytes, Error> {
        let mut request = self.request_with(&self.lasting, Method::GET, path);
        // Compressed on the way, the byte places would be others.
        request = request.header(header::ACCEPT_ENCODING, "identity");
        if at > 0 {
            request = request.header(header::RANGE, format!("bytes={at}-"));
            if let Some(tag) = tag {
                request = request.header(header::IF_RANGE, tag);
            }
        }
        let answer = tokio::time::timeout(REQUEST_TIMEOUT, self.send(request)).await;
        let body = answer.map_err(|_| Error::NoAnswer("timeout".into()))??;
        let text = |name| body.headers().get(name).and_then(|value| value.to_str().ok());
        let same = tag.is_none() || text(header::ETAG) == tag;
        if (at > 0 && body.status() != StatusCode::PARTIAL_CONTENT) || !same {
            return Err(Error::Unexpected("the file was replaced".into()));
        }
        let size = match text(header::CONTENT_RANGE) {
            Some(range) => range.rsplit('/').next().and_then(|size| size.parse().ok()),
            None => body.content_length(),
        };
        Ok(SongBytes { tag: text(header::ETAG).map(str::to_owned), size, body })
    }

    /// A `DELETE`, answered with `204`.
    pub(crate) async fn delete(&self, path: &str) -> Result<(), Error> {
        self.send(self.request(Method::DELETE, path)).await.map(|_| ())
    }

    /// A `POST` without a body, answered with `204`.
    pub async fn post_empty(&self, path: &str) -> Result<(), Error> {
        self.send(self.request(Method::POST, path)).await.map(drop)
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.request_with(&self.client, method, path)
    }

    /// `path` below `/api/v1/`, with its query.
    fn request_with(&self, client: &reqwest::Client, method: Method, path: &str) -> reqwest::RequestBuilder {
        let mut url = self.base.clone();
        let (path, query) = path.split_once('?').map_or((path, None), |(path, query)| (path, Some(query)));
        let path = format!("{}/api/v1/{path}", url.path().trim_end_matches('/'));
        url.set_path(&path);
        url.set_query(query);
        let request = client.request(method, url).header("Segno-Device", &self.device);
        match &self.token {
            Some(token) => {
                let mut value = header::HeaderValue::from_str(&format!("Bearer {}", token.reveal()))
                    .unwrap_or(header::HeaderValue::from_static("Bearer"));
                value.set_sensitive(true);
                request.header(header::AUTHORIZATION, value)
            }
            None => request,
        }
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response, Error> {
        let answer = request.send().await.map_err(no_answer)?;
        let time =
            answer.headers().get("Segno-Server-Time").and_then(|value| value.to_str().ok()?.parse().ok());
        if let (Some(times), Some(time)) = (&self.times, time) {
            let _ = times.send(time);
        }
        let status = answer.status();
        if status.is_success() || matches!(status, StatusCode::NOT_MODIFIED | StatusCode::SWITCHING_PROTOCOLS)
        {
            return Ok(answer);
        }
        if status.is_redirection() {
            return Err(Error::Unexpected(format!("redirect {}", status.as_u16())));
        }
        #[derive(Deserialize)]
        struct Problem {
            code: String,
        }
        let problem: serde_json::Value = answer.json().await.unwrap_or_default();
        let code = Problem::deserialize(&problem).map(|problem| problem.code).unwrap_or_default();
        match Code::new(status, &code) {
            code if status == StatusCode::UNAUTHORIZED && code != Code::Unauthorized => Err(Error::NotSegno),
            code => Err(Error::Refused { code, problem }),
        }
    }
}

/// For single requests, and for what stays open.
fn connections() -> reqwest::Result<(reqwest::Client, reqwest::Client)> {
    let builder = || {
        // Nor does a proxy get to read it.
        let builder = reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT).no_proxy();
        // The token never follows a redirect (REQ-SEC-01).
        builder.redirect(reqwest::redirect::Policy::none())
    };
    Ok((builder().timeout(REQUEST_TIMEOUT).build()?, builder().http1_only().build()?))
}

async fn read<T: DeserializeOwned>(answer: reqwest::Response) -> Result<T, Error> {
    let body = answer.bytes().await.map_err(no_answer)?;
    // Only the place of the mistake: serde's own text can quote the body.
    serde_json::from_slice(&body)
        .map_err(|error| Error::Unexpected(format!("line {} column {}", error.line(), error.column())))
}

fn no_answer(error: reqwest::Error) -> Error {
    let kind = match () {
        () if error.is_timeout() => "timeout",
        () if error.is_connect() => "cannot connect",
        () => "connection broken",
    };
    Error::NoAnswer(kind.into())
}

fn parse_address(address: &str) -> Result<Url, BadAddress> {
    let address = address.trim();
    let with_scheme = if address.contains("://") { address.to_owned() } else { format!("http://{address}") };
    let mut url = Url::parse(&with_scheme).map_err(|_| BadAddress)?;
    let plain =
        matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none();
    if !plain || url.host_str().is_none_or(str::is_empty) {
        return Err(BadAddress);
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::device::DeviceKind;

    #[test]
    fn addresses_as_people_type_them() {
        let same = ["music.example:7440", " http://music.example:7440/ ", "HTTP://Music.example:7440"];
        for address in same {
            assert_eq!(parse_address(address).unwrap().as_str(), "http://music.example:7440/", "{address}");
        }
        assert_eq!(parse_address("https://music.example/segno").unwrap().path(), "/segno");
        for address in ["", "http://", "ftp://music.example", "http://user:word@music.example"] {
            assert_eq!(parse_address(address), Err(BadAddress), "{address}");
        }
    }

    #[test]
    fn codes_without_a_segno_body() {
        assert_eq!(Code::new(StatusCode::BAD_GATEWAY, ""), Code::Unavailable);
        assert_eq!(Code::new(StatusCode::PRECONDITION_FAILED, ""), Code::VersionConflict);
        assert_eq!(Code::new(StatusCode::IM_A_TEAPOT, ""), Code::Other("418".into()));
        assert_eq!(Code::new(StatusCode::CONFLICT, "not_active"), Code::NotActive);
        assert_eq!(Code::new(StatusCode::UNAUTHORIZED, "unauthorized"), Code::Unauthorized);
        for (status, code) in [(StatusCode::UNAUTHORIZED, ""), (StatusCode::FORBIDDEN, "unauthorized")] {
            assert_ne!(
                Code::new(status, code),
                Code::Unauthorized,
                "only Segno's own 401 is about the token"
            );
        }
    }

    #[tokio::test]
    async fn every_answer_tells_segnos_time() {
        let device = Device {
            install_id: "i".into(),
            name: "PC".into(),
            platform: "linux".into(),
            model: None,
            app: "segno-linux".into(),
            app_name: "Segno".into(),
            app_version: "0".into(),
            kind: DeviceKind::Desktop,
            player: true,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (sender, mut times) = mpsc::unbounded_channel();
        let address = listener.local_addr().unwrap().to_string();
        let http = Http::new(&address, &device).unwrap().with_times(sender);
        assert_eq!(http.install_id(), "i");
        let segno = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(socket.read_buf(&mut request).await.unwrap() > 0);
            }
            let answer =
                b"HTTP/1.1 200 OK\r\nSegno-Server-Time: 1798121004738\r\ncontent-length: 2\r\n\r\n{}";
            socket.write_all(answer).await.unwrap();
        };
        let (answer, ()) = tokio::join!(http.get::<serde_json::Value>("server"), segno);
        assert_eq!(answer.unwrap(), serde_json::json!({}));
        assert_eq!(times.try_recv(), Ok(1_798_121_004_738));
    }
}
