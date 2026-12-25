//! What libmpv keeps in memory. A test of its own, because it measures the whole process.
#![cfg(all(target_os = "linux", target_env = "gnu"))]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io::{self, Write},
    process::{Command as Process, Stdio},
    sync::{Arc, mpsc},
    time::Duration,
};

use segno_client::player::{Command, Event, Item, Media, Player, StartId, Stream, Why};
use segno_player_mpv::{MpvPlayer, Output};

const MB: usize = 1 << 20;

struct Song(Arc<Vec<u8>>);

struct Reader(Arc<Vec<u8>>, usize);

impl Media for Song {
    fn open(&self) -> Box<dyn Stream> {
        Box::new(Reader(self.0.clone(), 0))
    }
}

impl Stream for Reader {
    fn size(&mut self) -> Option<u64> {
        Some(self.0.len() as u64)
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = &self.0[self.1.min(self.0.len())..];
        let read = left.len().min(buffer.len());
        buffer[..read].copy_from_slice(&left[..read]);
        self.1 += read;
        Ok(read)
    }

    fn seek(&mut self, to: u64) -> io::Result<()> {
        self.1 = to as usize;
        Ok(())
    }

    fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| {})
    }
}

/// Noise, which FLAC cannot make smaller: about 10 MB in a minute.
fn noise(start: u64, seconds: usize) -> Item {
    let mut value = 1_u32;
    let samples = (0..seconds * 44_100 * 2).flat_map(|_| {
        value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((value >> 16) as u16).to_le_bytes()
    });
    let samples: Vec<u8> = samples.collect();
    let mut ffmpeg = Process::new("ffmpeg")
        .args(["-v", "error", "-f", "s16le", "-ar", "44100", "-ac", "2", "-i", "-", "-f", "flac", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("ffmpeg is needed for this test");
    let mut input = ffmpeg.stdin.take().unwrap();
    let writer = std::thread::spawn(move || input.write_all(&samples).unwrap());
    let file = ffmpeg.wait_with_output().unwrap().stdout;
    writer.join().unwrap();
    Item { start: StartId(start), media: Arc::new(Song(Arc::new(file))), gain_db: 0.0 }
}

/// What is in use, without what glibc keeps for later.
fn in_use() -> usize {
    // SAFETY: no preconditions.
    #[allow(unsafe_code)]
    unsafe {
        libc::malloc_trim(0);
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|line| line.starts_with("RssAnon:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() * 1024
}

#[test]
fn songs_that_are_over_leave_the_memory() {
    let (sender, events) = mpsc::channel();
    let player = MpvPlayer::start("Test", &Output::Silent, move |event| drop(sender.send(event))).unwrap();
    let place_of = |start: u64, from: u64| loop {
        match events.recv_timeout(Duration::from_secs(10)).expect("no event for 10 s") {
            Event::Place { start: StartId(of), ms } if of == start && ms >= from => return,
            _ => {}
        }
    };
    let (long, short) = (noise(1, 240), noise(2, 20));
    // The files themselves stay, so that they do not count.
    let _files = (long.media.clone(), short.media.clone());
    let before = in_use();

    player.send(Command::Load { current: long, next: None, at_ms: 0, fades_in: false, why: Why::Pressed });
    place_of(1, 2_000);
    let with_long = in_use() - before;
    assert!(with_long > 35 * MB, "read ahead: {} MB", with_long / MB);

    player.send(Command::Load { current: short, next: None, at_ms: 0, fades_in: false, why: Why::Pressed });
    place_of(2, 6_000);
    let left = in_use().saturating_sub(before);
    // The player itself and the short song take up to 17 MB (ARM64), however often songs change.
    assert!(left < 20 * MB, "still there: {} MB of {} MB", left / MB, with_long / MB);
}
