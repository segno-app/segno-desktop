//! A song's bytes from Segno, taken up again at the same byte when the connection breaks (REQ-SND-01, 04; §6.2).

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use bytes::{Buf, Bytes};
use tokio::{runtime::Handle, sync::mpsc, time};

use crate::{
    http::{Code, Error, Http},
    player::{Media, Stream},
};

/// Without a byte for so long, the connection counts as broken.
const SILENT: Duration = Duration::from_secs(5);
/// The waits before each try to take a broken stream up again.
const AGAIN: [Duration; 4] =
    [Duration::ZERO, Duration::from_millis(500), Duration::from_secs(1), Duration::from_secs(3)];
/// Pieces that wait for the player. More of them would only fill the memory.
const WAITING: usize = 16;

pub struct SongMedia {
    pub http: Http,
    pub song_id: String,
    pub suffix: Option<String>,
    pub runtime: Handle,
}

impl Media for SongMedia {
    fn song(&self) -> Option<&str> {
        Some(&self.song_id)
    }

    fn suffix(&self) -> Option<&str> {
        self.suffix.as_deref()
    }

    fn open(&self) -> Box<dyn Stream> {
        let path = format!("songs/{}/stream", crate::http::segment(&self.song_id));
        let source = Source { http: self.http.clone(), path, runtime: self.runtime.clone() };
        let cancelled = Arc::new(Cancelled::default());
        let pieces = source.read_from(0, None, &cancelled);
        Box::new(SongStream {
            source,
            cancelled,
            pieces,
            rest: Bytes::new(),
            whole: None,
            size: None,
            at: 0,
            ended: false,
            broken: false,
        })
    }
}

struct Source {
    http: Http,
    path: String,
    runtime: Handle,
}

#[derive(Default)]
struct Cancelled {
    said: AtomicBool,
    wake: tokio::sync::Notify,
}

enum Piece {
    /// Comes first: the tag and the size of the whole file.
    Whole {
        tag: Option<String>,
        size: Option<u64>,
    },
    Bytes(Bytes),
    End,
}

struct SongStream {
    source: Source,
    cancelled: Arc<Cancelled>,
    pieces: mpsc::Receiver<Piece>,
    rest: Bytes,
    whole: Option<Option<String>>,
    size: Option<u64>,
    /// The next byte `read` gives.
    at: u64,
    ended: bool,
    broken: bool,
}

impl Source {
    /// Reads on a thread of the core. It ends when the receiver is dropped.
    fn read_from(&self, at: u64, tag: Option<String>, cancelled: &Arc<Cancelled>) -> mpsc::Receiver<Piece> {
        let (sender, pieces) = mpsc::channel(WAITING);
        let (http, path, cancelled) = (self.http.clone(), self.path.clone(), cancelled.clone());
        self.runtime.spawn(async move {
            let cancel = async {
                let woken = cancelled.wake.notified();
                if !cancelled.said.load(Ordering::SeqCst) {
                    woken.await;
                }
            };
            tokio::select! {
                () = pump(&http, &path, at, tag, &sender) => {}
                () = cancel => {}
                () = sender.closed() => {}
            }
        });
        pieces
    }
}

/// A broken end is a channel without `End`.
async fn pump(http: &Http, path: &str, mut at: u64, mut tag: Option<String>, sender: &mpsc::Sender<Piece>) {
    let mut tries = AGAIN.iter();
    let mut first = true;
    while let Some(wait) = tries.next() {
        time::sleep(*wait).await;
        let mut answer = match http.stream(path, at, tag.as_deref()).await {
            Ok(answer) => answer,
            Err(Error::NoAnswer(why)) => {
                tracing::info!(why, at, "stream: no connection");
                continue;
            }
            Err(error @ (Error::NotSegno | Error::Refused { code: Code::Unavailable, .. })) => {
                tracing::info!(%error, at, "stream: Segno is not ready");
                continue;
            }
            Err(error) => {
                tracing::warn!(%error, at, "stream: refused");
                return;
            }
        };
        if std::mem::take(&mut first) {
            tag.clone_from(&answer.tag);
            if sender.send(Piece::Whole { tag: answer.tag.take(), size: answer.size }).await.is_err() {
                return;
            }
        }
        loop {
            match time::timeout(SILENT, answer.body.chunk()).await {
                Ok(Ok(Some(bytes))) => {
                    at += bytes.len() as u64;
                    // It works again, so the next break is a new one.
                    tries = AGAIN.iter();
                    if sender.send(Piece::Bytes(bytes)).await.is_err() {
                        return;
                    }
                }
                Ok(Ok(None)) if answer.size.is_none_or(|size| at >= size) => {
                    let _ = sender.send(Piece::End).await;
                    return;
                }
                _ => break,
            }
        }
        tracing::info!(at, "stream: broken off");
        if tag.is_none() {
            // Nothing says whether it would still be the same file.
            return;
        }
    }
}

impl SongStream {
    fn broken() -> io::Error {
        io::Error::from(io::ErrorKind::ConnectionAborted)
    }

    /// Takes the next piece. `false` at the end.
    fn next(&mut self) -> io::Result<bool> {
        if self.cancelled.said.load(Ordering::SeqCst) {
            return Err(Self::broken());
        }
        match self.pieces.blocking_recv() {
            Some(Piece::Whole { tag, size }) => {
                if self.whole.is_none() {
                    (self.whole, self.size) = (Some(tag), size);
                }
                Ok(true)
            }
            Some(Piece::Bytes(bytes)) => {
                self.rest = bytes;
                Ok(true)
            }
            Some(Piece::End) => {
                self.ended = true;
                Ok(false)
            }
            None => {
                self.broken = true;
                Err(Self::broken())
            }
        }
    }
}

impl Stream for SongStream {
    fn size(&mut self) -> Option<u64> {
        while self.whole.is_none() && self.next().ok()? {}
        self.size
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        while self.rest.is_empty() {
            if self.ended || !self.next()? {
                return Ok(0);
            }
        }
        let count = self.rest.len().min(buffer.len());
        self.rest.copy_to_slice(&mut buffer[..count]);
        self.at += count as u64;
        Ok(count)
    }

    fn seek(&mut self, to: u64) -> io::Result<()> {
        let _ = self.size();
        let Some(tag) = &self.whole else { return Err(Self::broken()) };
        // libmpv goes to the start once it has opened a song, where the stream is anyway.
        if to == self.at && !self.broken {
            return Ok(());
        }
        (self.at, self.broken, self.rest) = (to, false, Bytes::new());
        self.ended = self.size.is_some_and(|size| to >= size);
        if !self.ended {
            self.pieces = self.source.read_from(to, tag.clone(), &self.cancelled);
        }
        Ok(())
    }

    fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
        let cancelled = self.cancelled.clone();
        Arc::new(move || {
            cancelled.said.store(true, Ordering::SeqCst);
            cancelled.wake.notify_waiters();
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::device::{Device, DeviceKind};

    const SONG: &[u8] = b"0123456789";

    fn device() -> Device {
        Device {
            install_id: "i".into(),
            name: "PC".into(),
            platform: "linux".into(),
            model: None,
            app: "segno-linux".into(),
            app_name: "Segno".into(),
            app_version: "0".into(),
            kind: DeviceKind::Desktop,
            player: true,
        }
    }

    /// Serves the song. The first answer breaks off after `breaks` bytes. Gives the places that were asked for.
    async fn segno(breaks: usize) -> (SongMedia, Arc<Mutex<Vec<usize>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http = Http::new(&listener.local_addr().unwrap().to_string(), &device()).unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let places = asked.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    assert!(socket.read_buf(&mut request).await.unwrap() > 0);
                }
                let request = String::from_utf8(request).unwrap().to_lowercase();
                let from = request.split("range: bytes=").nth(1).and_then(|rest| rest.split('-').next());
                let from = from.map_or(0, |from| from.parse().unwrap());
                let is_first = places.lock().unwrap().is_empty();
                places.lock().unwrap().push(from);
                let (size, length) = (SONG.len(), SONG.len() - from);
                let status = if request.contains("range:") {
                    format!("206 Partial Content\r\ncontent-range: bytes {from}-{}/{size}", size - 1)
                } else {
                    "200 OK".into()
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\netag: \"one\"\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n"
                );
                socket.write_all(head.as_bytes()).await.unwrap();
                let end = if is_first { breaks } else { size };
                socket.write_all(&SONG[from..end]).await.unwrap();
            }
        });
        let (song_id, suffix) = ("so_1".into(), Some("flac".into()));
        (SongMedia { http, song_id, suffix, runtime: Handle::current() }, asked)
    }

    fn rest(stream: &mut dyn Stream) -> Vec<u8> {
        let (mut all, mut buffer) = (Vec::new(), [0; 4]);
        loop {
            match stream.read(&mut buffer).unwrap() {
                0 => return all,
                count => all.extend(&buffer[..count]),
            }
        }
    }

    /// A proxy that wants a sign-in for a moment does not end the song.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_401_that_is_not_segnos_is_tried_again() {
        let (mut media, asked) = segno(SONG.len()).await;
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let segno = media.http.address().trim_start_matches("http://").to_owned();
        media.http = Http::new(&proxy.local_addr().unwrap().to_string(), &device()).unwrap();
        tokio::spawn(async move {
            let (mut first, _) = proxy.accept().await.unwrap();
            assert!(first.read(&mut [0; 4096]).await.unwrap() > 0);
            let answer = b"HTTP/1.1 401 Unauthorized\r\nconnection: close\r\ncontent-length: 0\r\n\r\n";
            first.write_all(answer).await.unwrap();
            drop(first);
            let (mut second, _) = proxy.accept().await.unwrap();
            let mut there = tokio::net::TcpStream::connect(segno).await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut second, &mut there).await;
        });
        let read = tokio::task::spawn_blocking(move || rest(&mut *media.open())).await.unwrap();
        assert_eq!(read, SONG);
        assert_eq!(*asked.lock().unwrap(), [0]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn going_to_the_place_where_it_is_asks_for_nothing() {
        let (media, asked) = segno(SONG.len()).await;
        let read = tokio::task::spawn_blocking(move || {
            let mut stream = media.open();
            assert_eq!(stream.size(), Some(10));
            stream.seek(0).unwrap();
            assert_eq!(stream.read(&mut [0; 3]).unwrap(), 3);
            stream.seek(3).unwrap();
            assert_eq!(rest(&mut *stream), b"3456789");
            stream.seek(10).unwrap();
            assert_eq!(rest(&mut *stream), b"");
            stream.seek(8).unwrap();
            rest(&mut *stream)
        });
        assert_eq!(read.await.unwrap(), b"89");
        assert_eq!(*asked.lock().unwrap(), [0, 8]);
    }

    /// REQ-SND-04.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_broken_stream_goes_on_at_the_same_byte() {
        let (media, asked) = segno(4).await;
        let read = tokio::task::spawn_blocking(move || rest(&mut *media.open()));
        assert_eq!(read.await.unwrap(), SONG);
        assert_eq!(*asked.lock().unwrap(), [0, 4]);
    }
}
