//! The push channel: reads Connect v2 WebSocket frames into `segno_core::api::WsEnvelope` and `News` (§11).

use futures_util::{SinkExt, StreamExt};
use segno_core::api::WsEnvelope;
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::{
    Message,
    protocol::{CloseFrame, frame::coding::CloseCode},
};

use crate::{
    api::ResumePoint,
    http::{Code, Error, Http},
    library::{Server, Versions},
    machine::{News, link::Why},
};

/// The app quits, so this computer is offline at once (§11.1).
const CLOSE_QUIT: u16 = 4000;

#[derive(Debug)]
pub enum Incoming {
    Heard,
    Frame {
        envelope: Box<WsEnvelope>,
        /// On `hello`, the server-assigned device ID for this session.
        hello_device_id: Option<String>,
        /// On `hello`, the heartbeat interval in ms.
        hello_heartbeat_ms: Option<u64>,
        /// Server wall time from the envelope, for sleep-gap detection.
        server_ms: u64,
        /// Optional library/metadata news for UI cache invalidation.
        news: Option<News>,
    },
    /// Read after a refusal.
    Server(Server),
    /// Nothing follows after one of these two.
    Unauthorized,
    Closed {
        code: Option<u16>,
        why: Why,
    },
}

impl Incoming {
    pub const BROKEN: Self = Self::Closed { code: None, why: Why::NoAnswer };
}

/// One connection. Dropping it ends it.
pub struct Push {
    pub incoming: mpsc::UnboundedReceiver<Incoming>,
    quit: Option<oneshot::Sender<u16>>,
    task: tokio::task::JoinHandle<()>,
}

impl Push {
    pub fn open(http: Http, since: Option<String>) -> Self {
        let (sender, incoming) = mpsc::unbounded_channel();
        let (quit, on_quit) = oneshot::channel();
        let task = tokio::spawn(async move {
            let last = match run(&http, since.as_deref(), &sender, on_quit).await {
                Ok(code) => Incoming::Closed { code, why: Why::NoAnswer },
                Err(Error::Refused { code: Code::Unauthorized, .. }) => Incoming::Unauthorized,
                Err(Error::Refused { code: Code::Unavailable | Code::RateLimited, .. }) => {
                    Incoming::Closed { code: None, why: Why::ServerError }
                }
                Err(Error::Refused { .. }) => {
                    let mut why = Why::ServerError;
                    if let Ok(server) = http.get::<Server>("server").await {
                        if server.versions() != Versions::Fit {
                            why = Why::WrongVersion;
                        }
                        let _ = sender.send(Incoming::Server(server));
                    }
                    Incoming::Closed { code: None, why }
                }
                Err(_) => Incoming::Closed { code: None, why: Why::NoAnswer },
            };
            let _ = sender.send(last);
        });
        Self { incoming, quit: Some(quit), task }
    }

    /// Closes with the given code (`CLOSE_QUIT` on quit) and waits until that is on its way.
    pub async fn close(mut self, code: u16) {
        if let Some(quit) = self.quit.take() {
            let _ = quit.send(code);
        }
        let _ = (&mut self.task).await;
    }

    pub async fn quit(self) {
        self.close(CLOSE_QUIT).await;
    }
}

impl Drop for Push {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Reads until the end. Gives the close code.
async fn run(
    http: &Http,
    since: Option<&str>,
    sender: &mpsc::UnboundedSender<Incoming>,
    mut on_quit: oneshot::Receiver<u16>,
) -> Result<Option<u16>, Error> {
    let mut socket = tokio::select! {
        socket = http.open_push(since) => socket?,
        _ = &mut on_quit => return Ok(None),
    };
    loop {
        let message = tokio::select! {
            message = socket.next() => message,
            code = &mut on_quit => {
                let code = code.unwrap_or(CLOSE_QUIT);
                let reason = if code == CLOSE_QUIT { "quit" } else { "" };
                let _ = socket.close(Some(CloseFrame { code: CloseCode::from(code), reason: reason.into() })).await;
                return Ok(None);
            }
        };
        let incoming = match message {
            Some(Ok(Message::Text(text))) => read(&text),
            Some(Ok(Message::Ping(_))) => {
                // The library has the pong ready; this sends it.
                let _ = socket.flush().await;
                Incoming::Heard
            }
            Some(Ok(Message::Close(frame))) => return Ok(frame.map(|frame| frame.code.into())),
            Some(Ok(_)) => Incoming::Heard,
            Some(Err(_)) | None => return Ok(None),
        };
        if sender.send(incoming).is_err() {
            return Ok(None);
        }
    }
}

fn read(text: &str) -> Incoming {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw<'a> {
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(borrow)]
        data: Option<&'a serde_json::value::RawValue>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct HelloMeta {
        #[serde(default)]
        device_id: String,
        #[serde(default)]
        heartbeat_ms: u64,
    }
    #[derive(Deserialize)]
    struct UserData {
        kind: String,
        id: String,
        #[serde(default)]
        rating: u8,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Gone {
        target_id: String,
    }
    #[derive(Deserialize)]
    struct Library {
        generation: Option<String>,
    }
    #[derive(Deserialize)]
    struct Media {
        kind: String,
        ids: Vec<String>,
    }

    let Ok(envelope) = serde_json::from_str::<WsEnvelope>(text) else {
        tracing::warn!("push: ignoring malformed v2 frame");
        return Incoming::Heard;
    };
    let server_ms = envelope.server_time.as_ms();
    let raw = serde_json::from_str::<Raw>(text).ok();
    let body = raw.as_ref().and_then(|r| r.data).map_or("null", |d| d.get());
    let kind = raw.as_ref().map_or("", |r| r.kind.as_str());

    let (hello_device_id, hello_heartbeat_ms) = if kind == "hello" {
        match serde_json::from_str::<HelloMeta>(body) {
            Ok(meta) => (
                (!meta.device_id.is_empty()).then_some(meta.device_id),
                (meta.heartbeat_ms > 0).then_some(meta.heartbeat_ms),
            ),
            Err(_) => (None, None),
        }
    } else {
        (None, None)
    };

    let news = match kind {
        "userdata.updated" => serde_json::from_str::<UserData>(body).ok().and_then(|data| {
            (data.kind == "album").then_some(News::Rated { album_id: data.id, rating: data.rating })
        }),
        "library.changed" => {
            let generation = serde_json::from_str::<Library>(body).ok().and_then(|l| l.generation);
            Some(News::Library { generation })
        }
        "media.ready" => serde_json::from_str::<Media>(body)
            .ok()
            .and_then(|media| (media.kind == "waveform").then_some(News::Waveforms(media.ids))),
        "resume.updated" => serde_json::from_str::<ResumePoint>(body)
            .ok()
            .map(|point| News::Resume { album_id: point.target_id.clone(), point: Some(Box::new(point)) }),
        "resume.deleted" => serde_json::from_str::<Gone>(body)
            .ok()
            .map(|Gone { target_id }| News::Resume { album_id: target_id, point: None }),
        "queue.created" | "queue.updated" | "queue.deleted" => Some(News::Queues),
        "resync" => Some(News::All),
        _ => None,
    };

    Incoming::Frame { envelope: Box::new(envelope), hello_device_id, hello_heartbeat_ms, server_ms, news }
}
