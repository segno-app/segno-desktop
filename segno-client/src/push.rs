//! The push channel: turns Segno's frames into events (§11).

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::{
    Message,
    protocol::{CloseFrame, frame::coding::CloseCode},
};

use crate::{
    api::{ResumePoint, Time},
    http::{Code, Error, Http},
    library::{Server, Versions},
    machine::{Frame, News, link::Why},
};

/// The app quits, so this computer is offline at once (§11.1).
const CLOSE_QUIT: u16 = 4000;

#[derive(Debug)]
pub enum Incoming {
    Heard,
    Frame {
        id: u64,
        server_ms: Option<u64>,
        frame: Frame,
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
    quit: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl Push {
    pub fn open(http: Http, since: Option<u64>) -> Self {
        let (sender, incoming) = mpsc::unbounded_channel();
        let (quit, on_quit) = oneshot::channel();
        let task = tokio::spawn(async move {
            let last = match run(&http, since, &sender, on_quit).await {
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

    /// Closes with "quit" and waits until that is on its way.
    pub async fn quit(mut self) {
        if let Some(quit) = self.quit.take() {
            let _ = quit.send(());
        }
        let _ = (&mut self.task).await;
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
    since: Option<u64>,
    sender: &mpsc::UnboundedSender<Incoming>,
    mut on_quit: oneshot::Receiver<()>,
) -> Result<Option<u16>, Error> {
    let mut socket = tokio::select! {
        socket = http.open_push(since) => socket?,
        _ = &mut on_quit => return Ok(None),
    };
    loop {
        let message = tokio::select! {
            message = socket.next() => message,
            _ = &mut on_quit => {
                let _ = socket.close(Some(CloseFrame { code: CloseCode::from(CLOSE_QUIT), reason: "quit".into() })).await;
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
    struct Envelope<'a> {
        #[serde(default)]
        id: u64,
        #[serde(rename = "type", default)]
        kind: String,
        server_time: Option<jiff::Timestamp>,
        #[serde(borrow)]
        data: Option<&'a serde_json::value::RawValue>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Hello {
        heartbeat_ms: u64,
        #[serde(default)]
        device_id: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CommandResult {
        command_id: String,
        #[serde(default)]
        reason: String,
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

    let Ok(envelope) = serde_json::from_str::<Envelope>(text) else {
        tracing::warn!("push: a frame that is no event");
        return Incoming::Heard;
    };
    let server_ms = envelope.server_time.and_then(|time| u64::try_from(time.as_millisecond()).ok());
    let body = envelope.data.map_or("null", |data| data.get());
    let frame = match envelope.kind.as_str() {
        "hello" => serde_json::from_str(body)
            .map(|Hello { heartbeat_ms, device_id }| Frame::Hello { heartbeat_ms, device_id }),
        "live.updated" => serde_json::from_str(body).map(|view| Frame::Live(Box::new(view))),
        "command.done" => serde_json::from_str(body)
            .map(|CommandResult { command_id, .. }| Frame::Result { command_id, result: Ok(()) }),
        "command.failed" => serde_json::from_str(body)
            .map(|CommandResult { command_id, reason }| Frame::Result { command_id, result: Err(reason) }),
        "queue.command" => serde_json::from_str(body)
            .map(|command| Frame::Command { command: Box::new(command), sent: server_ms.map(Time) }),
        "userdata.updated" => serde_json::from_str(body).map(|data| match data {
            UserData { kind, id, rating } if kind == "album" => {
                Frame::News(News::Rated { album_id: id, rating })
            }
            _ => Frame::Other,
        }),
        // Whatever it says: pages are read again.
        "library.changed" => {
            let generation = serde_json::from_str(body).ok().and_then(|Library { generation }| generation);
            Ok(Frame::News(News::Library { generation }))
        }
        "media.ready" => serde_json::from_str(body).map(|media| match media {
            Media { kind, ids } if kind == "waveform" => Frame::News(News::Waveforms(ids)),
            _ => Frame::Other,
        }),
        "resume.updated" => serde_json::from_str::<ResumePoint>(body).map(|point| {
            Frame::News(News::Resume { album_id: point.target_id.clone(), point: Some(Box::new(point)) })
        }),
        "resume.deleted" => serde_json::from_str(body)
            .map(|Gone { target_id }| Frame::News(News::Resume { album_id: target_id, point: None })),
        "queue.created" | "queue.updated" | "queue.deleted" => Ok(Frame::News(News::Queues)),
        "resync" => Ok(Frame::News(News::All)),
        _ => Ok(Frame::Other),
    };
    let frame = frame.unwrap_or_else(|error| {
        let (kind, line, column) = (&envelope.kind, error.line(), error.column());
        tracing::warn!(kind, line, column, "push: an event that is not as the contract says");
        Frame::Other
    });
    Incoming::Frame { id: envelope.id, server_ms, frame }
}
