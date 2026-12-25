//! Real libmpv, real FLAC files, and every sample compared. Silent. Needs `ffmpeg` to make the files.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    f64::consts::TAU,
    fs,
    io::{self, Write},
    path::PathBuf,
    process::{Command as Process, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use segno_client::player::{Command, Event, Item, Media, Player, Reason, StartId, Stream, Why};
use segno_player_mpv::{MpvPlayer, Output};

const RATE: usize = 44_100;

/// A rising tone in stereo, so that a missing or doubled sample shows anywhere.
fn tone(samples: usize) -> Vec<[i16; 2]> {
    let mut phase = 0.0;
    let sample = |index: usize| {
        phase += (200.0 + index as f64 / 200.0) / RATE as f64;
        let value = (f64::sin(phase * TAU) * 12_000.0) as i16;
        [value, -value]
    };
    (0..samples).map(sample).collect()
}

fn flac(samples: &[[i16; 2]]) -> Vec<u8> {
    flac_with("2", samples)
}

fn flac_with(channels: &str, samples: &[[i16; 2]]) -> Vec<u8> {
    let mut ffmpeg = Process::new("ffmpeg")
        .args(["-v", "error", "-f", "s16le", "-ar", "44100", "-ac", "2", "-i", "-"])
        .args(["-ac", channels, "-f", "flac", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("ffmpeg is needed for this test");
    let bytes: Vec<u8> = samples.iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
    let mut input = ffmpeg.stdin.take().unwrap();
    let writer = std::thread::spawn(move || input.write_all(&bytes).unwrap());
    let output = ffmpeg.wait_with_output().unwrap();
    writer.join().unwrap();
    output.stdout
}

#[derive(Clone, Copy, PartialEq)]
enum Then {
    End,
    Fail,
    /// The connection breaks once. Where it is read again after that, everything is there.
    FailOnce,
    /// Nothing more comes until it is cancelled.
    Hang,
}

/// A file in memory that is there up to a byte, and what follows then.
struct Memory {
    bytes: Arc<Vec<u8>>,
    until: usize,
    then: Then,
    /// Whether its size is told. Segno does not know that of a file it is still converting.
    sized: bool,
}

struct Reader {
    bytes: Arc<Vec<u8>>,
    until: usize,
    then: Then,
    sized: bool,
    at: usize,
    cancelled: Arc<(Mutex<bool>, Condvar)>,
}

impl Media for Memory {
    fn open(&self) -> Box<dyn Stream> {
        let (bytes, cancelled) = (self.bytes.clone(), Arc::default());
        Box::new(Reader { bytes, until: self.until, then: self.then, sized: self.sized, at: 0, cancelled })
    }
}

impl Stream for Reader {
    fn size(&mut self) -> Option<u64> {
        self.sized.then_some(self.bytes.len() as u64)
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        // Small pieces, as from a network.
        let read = (self.until.saturating_sub(self.at)).min(buffer.len()).min(4096);
        buffer[..read].copy_from_slice(&self.bytes[self.at..self.at + read]);
        self.at += read;
        match self.then {
            Then::Fail if read == 0 => Err(io::ErrorKind::ConnectionReset.into()),
            Then::FailOnce if read == 0 && self.until < self.bytes.len() => {
                self.until = self.bytes.len();
                Err(io::ErrorKind::ConnectionReset.into())
            }
            Then::Hang if read == 0 => {
                let (cancelled, changed) = &*self.cancelled;
                drop(changed.wait_while(cancelled.lock().unwrap(), |cancelled| !*cancelled).unwrap());
                Err(io::ErrorKind::Interrupted.into())
            }
            _ => Ok(read),
        }
    }

    fn seek(&mut self, to: u64) -> io::Result<()> {
        self.at = to as usize;
        Ok(())
    }

    fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
        let cancelled = self.cancelled.clone();
        Arc::new(move || {
            *cancelled.0.lock().unwrap() = true;
            cancelled.1.notify_all();
        })
    }
}

/// Its first stream fails at once, as in a short outage while the song is read ahead.
struct FailsOnce {
    song: Memory,
    opened: AtomicU64,
}

impl Media for FailsOnce {
    fn open(&self) -> Box<dyn Stream> {
        if self.opened.fetch_add(1, Ordering::SeqCst) > 0 {
            return self.song.open();
        }
        Memory { bytes: self.song.bytes.clone(), until: 0, then: Then::Fail, sized: true }.open()
    }
}

/// Holds the second half of a song back until the test lets it go. A file takes samples as fast as they come, so on a busy
/// computer a song could be over before the test has said what follows.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn open(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }

    fn hold(&self, item: Item, bytes: usize) -> Item {
        Item {
            media: Arc::new(Held { song: item.media, from: bytes as u64 / 2, gate: self.clone() }),
            ..item
        }
    }
}

struct Held {
    song: Arc<dyn Media>,
    from: u64,
    gate: Gate,
}

struct HeldReader {
    song: Box<dyn Stream>,
    from: u64,
    gate: Gate,
    at: u64,
}

impl Media for Held {
    fn open(&self) -> Box<dyn Stream> {
        Box::new(HeldReader { song: self.song.open(), from: self.from, gate: self.gate.clone(), at: 0 })
    }
}

impl Stream for HeldReader {
    fn size(&mut self) -> Option<u64> {
        self.song.size()
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.from {
            let (is_open, changed) = &*self.gate.0;
            drop(changed.wait_while(is_open.lock().unwrap(), |is_open| !*is_open).unwrap());
        }
        let read = self.song.read(buffer)?;
        self.at += read as u64;
        Ok(read)
    }

    fn seek(&mut self, to: u64) -> io::Result<()> {
        self.at = to;
        self.song.seek(to)
    }

    fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
        let (song, gate) = (self.song.canceller(), self.gate.clone());
        Arc::new(move || {
            gate.open();
            song();
        })
    }
}

fn item(start: u64, file: Vec<u8>) -> Item {
    let until = file.len();
    broken_item(start, file, until, Then::End)
}

fn broken_item(start: u64, file: Vec<u8>, until: usize, then: Then) -> Item {
    Item {
        start: StartId(start),
        media: Arc::new(Memory { bytes: Arc::new(file), until, then, sized: true }),
        gain_db: 0.0,
    }
}

struct Run {
    player: Option<MpvPlayer>,
    events: mpsc::Receiver<Event>,
    file: PathBuf,
}

impl Run {
    fn new(output: impl Fn(PathBuf) -> Output) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let name =
            format!("segno-player-{}-{}.pcm", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
        let file = std::env::temp_dir().join(name);
        // One that was stopped may have left it.
        let _ = fs::remove_file(&file);
        let (sender, events) = mpsc::channel();
        let tell = move |event| drop(sender.send(event));
        Self { player: Some(MpvPlayer::start("Test", &output(file.clone()), tell).unwrap()), events, file }
    }

    fn into_file() -> Self {
        Self::new(|path| Output::File { path, rate: RATE as u32, silence: false, keeps: false })
    }

    fn send(&self, command: Command) {
        self.player.as_ref().unwrap().send(command);
    }

    /// The next event that is not only a place.
    fn next(&self) -> Event {
        loop {
            match self.events.recv_timeout(Duration::from_secs(10)).expect("no event for 10 s") {
                Event::Place { .. } => {}
                event => return event,
            }
        }
    }

    /// Everything that was played, after the player has ended.
    fn samples(mut self) -> Vec<[f32; 2]> {
        drop(self.player.take());
        stereo(&fs::read(&self.file).unwrap())
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
    }
}

fn stereo(bytes: &[u8]) -> Vec<[f32; 2]> {
    let value = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    (0..bytes.len() / 8).map(|index| [value(index * 8), value(index * 8 + 4)]).collect()
}

/// Our own libmpv, on the Mac and on Windows, may start one sample early after a jump: that differs between computers.
/// Nobody hears it, and the rest must be the same.
fn early(played: usize, expected: usize) -> usize {
    let ours = cfg!(any(target_os = "macos", windows));
    usize::from(ours && played == expected + 1)
}

fn same(played: &[[f32; 2]], expected: &[[i16; 2]], factor: f32) {
    assert_eq!(played.len(), expected.len(), "samples");
    let differs = |(played, expected): (&[f32; 2], &[i16; 2])| {
        (0..2).any(|side| (played[side] - f32::from(expected[side]) / 32_768.0 * factor).abs() > 1e-6)
    };
    assert_eq!(played.iter().zip(expected).position(differs), None, "first sample that differs");
}

const S: fn(u64) -> StartId = StartId;

/// REQ-SND-02. The parts end in the middle of a FLAC frame.
#[test]
fn no_sample_is_missing_between_songs() {
    let tone = tone(5 * RATE);
    let (first, second) = (RATE * 2 + 1_234, RATE * 3 + 777);
    let parts = [&tone[..first], &tone[first..second], &tone[second..]].map(flac);
    let run = Run::into_file();
    let [one, two, three] = parts;
    let (gate, bytes) = (Gate::default(), two.len());
    let two = gate.hold(item(2, two), bytes);
    run.send(Command::Load {
        current: item(1, one),
        next: Some(two),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    assert_eq!(run.next(), Event::Advanced { from: S(1), to: S(2) });
    run.send(Command::SetNext(Some(item(3, three))));
    let mut events = vec![];
    while events.last() != Some(&Event::Ended(S(3))) {
        events.push(run.next());
        if events.last() == Some(&Event::NextIs(Some(S(3)))) {
            gate.open();
        }
    }
    assert!(
        events.contains(&Event::NextIs(Some(S(3)))) && events.contains(&Event::Sounding(S(2))),
        "{events:?}"
    );
    assert!(events.contains(&Event::Advanced { from: S(2), to: S(3) }), "{events:?}");
    same(&run.samples(), &tone, 1.0);
}

/// REQ-SND-02: on Linux the output loses the first milliseconds, so they are silence.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "only Linux needs the silence")]
fn the_silence_leaves_the_song_as_it_is() {
    let run = Run::new(|path| Output::File { path, rate: RATE as u32, silence: true, keeps: false });
    let tone = tone(RATE);
    run.send(Command::Load {
        current: item(1, flac(&tone)),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    let mut last = 0;
    let end = run.events.iter().find(|event| {
        if let Event::Place { ms, .. } = event {
            last = *ms;
        }
        !matches!(event, Event::Place { .. } | Event::Sounding(_))
    });
    assert_eq!(end, Some(Event::Ended(S(1))));
    assert!(last <= 1_050, "the silence before it does not count, {last}");
    let silence = vec![[0_i16; 2]; RATE / 20];
    same(&run.samples(), &[&silence[..], &tone].concat(), 1.0);
}

/// Also for one channel and for more than two, and for the shortest songs that libmpv plays.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "only Linux needs the silence")]
fn the_silence_fits_every_song() {
    // Both sides the same, or one channel would hear nothing.
    let tone: Vec<_> = tone(RATE).into_iter().map(|[value, _]| [value, value]).collect();
    for (channels, samples) in [("1", RATE), ("6", RATE), ("2", RATE / 5), ("2", RATE * 3 / 20)] {
        let run = Run::new(|path| Output::File { path, rate: RATE as u32, silence: true, keeps: false });
        let song = item(1, flac_with(channels, &tone[..samples]));
        run.send(Command::Load { current: song, next: None, at_ms: 0, fades_in: false, why: Why::Pressed });
        while run.next() != Event::Ended(S(1)) {}
        let played = run.samples();
        assert_eq!(played.len(), samples + RATE / 20, "{channels} channels, {samples} samples");
        let is_silent = |part: &[[f32; 2]]| part.iter().flatten().all(|value| *value == 0.0);
        let (before, song) = played.split_at(RATE / 20);
        assert!(is_silent(before) && !is_silent(&song[..200]), "{channels}");
    }
}

/// REQ-SND-02. A file takes every sample at once, but a real output still holds the end of a song when libmpv turns to
/// the next one. Were it thrown away there, the songs would be over too early.
#[test]
fn the_end_of_a_song_is_not_cut_off_by_the_next() {
    let run = Run::new(|_| Output::Silent);
    let song = |start| Item { gain_db: -(start as f64), ..item(start, flac(&tone(RATE))) };
    // Made before the music begins: on a busy computer that can take longer than a song.
    let [first, second, third, fourth] = [1, 2, 3, 4].map(song);
    run.send(Command::Load {
        current: first,
        next: Some(second),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    let began = Instant::now();
    loop {
        match run.next() {
            Event::Advanced { to, .. } if to == S(2) => run.send(Command::SetNext(Some(third.clone()))),
            Event::Advanced { to, .. } if to == S(3) => run.send(Command::SetNext(Some(fourth.clone()))),
            Event::Ended(_) => break,
            _ => {}
        }
    }
    let took = began.elapsed().as_millis();
    assert!((3_500..6_000).contains(&took), "4 s of music took {took} ms");
}

/// Two songs of a second in real time. Gives the time when the first one is heard to its end.
fn two_songs(run: &Run, next: Option<Item>) -> Instant {
    run.send(Command::Load {
        current: item(1, flac(&tone(RATE))),
        next,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    Instant::now() + Duration::from_secs(1)
}

fn sleep_until(time: Instant) {
    std::thread::sleep(time.saturating_duration_since(Instant::now()));
}

/// The sound output holds this much and more, so libmpv has turned to the next song by then.
const TAIL: Duration = Duration::from_millis(120);

/// REQ-SND-02. libmpv turns to it a quarter of a second earlier. A busy computer can be late once, a fault is there each time.
#[test]
fn the_next_song_is_told_when_it_is_heard() {
    let faults: Vec<_> = (0..3).map(|_| when_the_next_is_told()).take_while(Result::is_err).collect();
    assert!(faults.len() < 3, "{faults:?}");
}

fn when_the_next_is_told() -> Result<(), String> {
    const LIMIT: Duration = Duration::from_millis(60);
    // macOS wakes what runs in the background 150 ms late and more, and nothing the player does changes that.
    let woken_late = std::thread::spawn(|| {
        let wait = Duration::from_millis(250);
        let late = (0..5).map(|_| {
            let begun = Instant::now();
            std::thread::sleep(wait);
            begun.elapsed().saturating_sub(wait)
        });
        late.max().unwrap_or_default().min(Duration::from_millis(250))
    });
    let run = Run::new(|_| Output::Silent);
    let end = two_songs(&run, Some(item(2, flac(&tone(RATE)))));
    assert_eq!(run.next(), Event::Advanced { from: S(1), to: S(2) });
    let told = Instant::now();
    assert_eq!(run.next(), Event::Sounding(S(2)));
    let place = run.events.iter().find_map(|event| match event {
        Event::Place { ms, .. } => Some(Duration::from_millis(ms)),
        _ => None,
    });
    let (early, late) = (end.saturating_duration_since(told), told.saturating_duration_since(end));
    let woken_late = woken_late.join().unwrap();
    // However late it is told, the place is the one that is heard then.
    let is_right = place.is_some_and(|place| place.abs_diff(late) < LIMIT);
    if early < LIMIT && late < LIMIT + woken_late && is_right {
        return Ok(());
    }
    Err(format!("{early:?} too early, {late:?} too late, woken {woken_late:?} late, first place {place:?}"))
}

#[test]
fn stop_in_the_tail_is_the_end_of_it() {
    let run = Run::new(|_| Output::Silent);
    let end = two_songs(&run, Some(item(2, flac(&tone(RATE)))));
    sleep_until(end.checked_sub(TAIL).unwrap());
    run.send(Command::Stop);
    std::thread::sleep(Duration::from_millis(500));
    while run.events.try_recv().is_ok() {}
    assert!(run.events.recv_timeout(Duration::from_secs(1)).is_err());
}

/// All of a song may wait in the sound output while libmpv is two songs on. libmpv may take one
/// of 100 ms for no song at all.
#[test]
fn songs_shorter_than_the_tail_are_all_told_and_played() {
    let tone = tone(RATE);
    let short = |start| item(start, flac(&tone[..RATE / 5]));
    for output in
        [|_| Output::Silent, |path| Output::File { path, rate: RATE as u32, silence: false, keeps: false }]
    {
        let run = Run::new(output);
        run.send(Command::Load {
            current: item(1, flac(&tone)),
            next: Some(short(2)),
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        let mut told = vec![];
        loop {
            match run.next() {
                Event::Advanced { to, .. } => {
                    told.push(to.0);
                    run.send(Command::SetNext((to.0 < 6).then(|| short(to.0 + 1))));
                }
                // As the core does when the next song came too late.
                Event::Ended(StartId(6)) => break,
                Event::Ended(start) => {
                    told.push(start.0 + 1);
                    let next = (start.0 < 5).then(|| short(start.0 + 2));
                    run.send(Command::Load {
                        current: short(start.0 + 1),
                        next,
                        at_ms: 0,
                        fades_in: false,
                        why: Why::Pressed,
                    });
                }
                event @ Event::Failed { .. } => panic!("{event:?} after {told:?}"),
                _ => {}
            }
        }
        assert_eq!(told, [2, 3, 4, 5, 6]);
    }
}

/// A next song that does not come is told as soon as the one before is over, so that it can be seen loading.
#[test]
fn a_next_song_that_hangs_is_told() {
    let run = Run::new(|_| Output::Silent);
    let end = two_songs(&run, Some(broken_item(2, flac(&tone(RATE)), 100, Then::Hang)));
    assert_eq!(run.next(), Event::Advanced { from: S(1), to: S(2) });
    assert!(end.elapsed() < Duration::from_secs(3), "{:?}", end.elapsed());
}

/// The songs of `tests/songs` are `tone` in their format: 60,001 samples, which ends in the middle of a frame.
const LENGTH: usize = 60_001;

/// How far `played` is from the tone, as a part of its own strength. A format may lose a little, and one channel may be
/// spread over two at another strength.
fn distance(played: &[[f32; 2]], rate: usize) -> f32 {
    let mut phase = 0.0;
    let tone = (0..played.len()).map(|index| {
        phase += (200.0 + index as f64 / 200.0) / rate as f64;
        f64::sin(phase * TAU) as f32
    });
    let sums = played.iter().zip(tone).fold([0.0_f32; 3], |[both, own, whole], ([left, _], tone)| {
        [both + left * tone, own + tone * tone, whole + left * left]
    });
    let [both, own, whole] = sums;
    ((whole - both * both / own).max(0.0) / whole).sqrt()
}

/// The libmpv that ships with Segno for Windows and with Segno for Mac has FFmpeg patches for the ends of songs
/// (`patches`). The one of a Linux distribution has none. On a Mac the tests need the app's own.
const PATCHED: bool = cfg!(any(windows, target_os = "macos"));

/// How much too long an M4A song may get. An encoder fills the last frame of 1,024 samples up. FFmpeg 8 plays that
/// filling at the end of an M4A file, unless it is `PATCHED`. More than the rest of one frame is a fault there too.
fn filling(length: usize) -> usize {
    if PATCHED { 0 } else { length.next_multiple_of(1_024) - length }
}

/// REQ-SND-02: a song three times in a row, with and without a known size, and after one that was taken up in its middle.
/// Each may be longer by `filling`.
fn joins_exactly(name: &str, song: &[u8], rate: usize, filling: usize) {
    let song_bytes = song.len();
    let song = |start, sized| Item {
        media: Arc::new(Memory { bytes: Arc::new(song.to_vec()), until: song.len(), then: Then::End, sized }),
        ..item(start, vec![])
    };
    for (sized, at_ms) in [(true, 0), (false, 0), (true, 500)] {
        // An unpatched FFmpeg does not see where an MP3 of unknown size ends and plays its filling. Segno leaves the
        // size out only while it converts, and it converts to Opus only (§6.2).
        if !sized && !PATCHED && name.starts_with("MP3") {
            continue;
        }
        let run = Run::new(|path| Output::File { path, rate: rate as u32, silence: false, keeps: false });
        let gate = Gate::default();
        let second = gate.hold(song(2, sized), song_bytes);
        run.send(Command::Load {
            current: song(1, sized),
            next: Some(second),
            at_ms,
            fades_in: false,
            why: Why::Pressed,
        });
        loop {
            match run.next() {
                Event::Advanced { to, .. } if to == S(2) => run.send(Command::SetNext(Some(song(3, sized)))),
                Event::NextIs(_) => gate.open(),
                Event::Ended(_) => break,
                Event::Failed { .. } => panic!("{name} failed"),
                _ => {}
            }
        }
        let samples = run.samples();
        let how = format!("{name}, sized: {sized}, from {at_ms} ms");
        let shortest = if at_ms == 0 { 3 * LENGTH } else { 2 * LENGTH };
        assert!(
            (shortest..=3 * (LENGTH + filling)).contains(&samples.len()),
            "{how}: {} samples",
            samples.len()
        );
        if filling > 0 {
            // Where each song begins is not known then.
            continue;
        }
        for (place, song) in samples.rchunks(LENGTH).filter(|song| song.len() == LENGTH).enumerate() {
            // Its edges too, where a fault at the join would be.
            for part in [&song[..LENGTH], &song[..2_000]] {
                let distance = distance(part, rate);
                assert!(distance < 0.1, "{how}: {distance} in the song {place} before the last");
            }
        }
    }
}

#[test]
fn songs_join_exactly() {
    joins_exactly("FLAC", include_bytes!("songs/mono-48.flac"), 48_000, 0);
    joins_exactly("Opus", include_bytes!("songs/stereo-48.opus"), 48_000, 0);
    joins_exactly("Opus, one channel", include_bytes!("songs/mono-48.opus"), 48_000, 0);
    joins_exactly("Vorbis", include_bytes!("songs/stereo-44.ogg"), 44_100, 0);
    joins_exactly("Vorbis, one channel", include_bytes!("songs/mono-48.ogg"), 48_000, 0);
    joins_exactly("MP3", include_bytes!("songs/stereo-44.mp3"), 44_100, 0);
    joins_exactly("MP3, one channel", include_bytes!("songs/mono-48.mp3"), 48_000, 0);
    joins_exactly("M4A", include_bytes!("songs/stereo-44.m4a"), 44_100, filling(LENGTH));
    joins_exactly("M4A, one channel", include_bytes!("songs/mono-48.m4a"), 48_000, filling(LENGTH));
}

/// A cover is a stream of its own, which no decoder here knows.
#[test]
fn songs_with_a_cover_join_exactly() {
    const LENGTH: usize = 100_001;
    for (name, song, filling) in [
        ("M4A", &include_bytes!("songs/cover.m4a")[..], filling(LENGTH)),
        ("MP3", &include_bytes!("songs/cover.mp3")[..], 0),
    ] {
        let run = Run::into_file();
        let (first, second) = (item(1, song.to_vec()), item(2, song.to_vec()));
        run.send(Command::Load {
            current: first,
            next: Some(second),
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        while run.next() != Event::Ended(S(2)) {}
        let samples = run.samples().len();
        assert!((2 * LENGTH..=2 * (LENGTH + filling)).contains(&samples), "{name}: {samples} samples");
    }
}

/// REQ-SND-03. The queue is edited while the next song is loaded already, so its gain is another one.
#[test]
fn a_new_gain_holds_for_all_of_the_next_song() {
    let tone = tone(2 * RATE);
    // The new song may come when libmpv is through with all it had. Then the output opens again.
    let run = Run::new(|path| Output::File { path, rate: RATE as u32, silence: false, keeps: true });
    let second =
        |start, factor: f64| Item { gain_db: 20.0 * factor.log10(), ..item(start, flac(&tone[RATE..])) };
    let first = item(1, flac(&tone[..RATE]));
    run.send(Command::Load {
        current: first,
        next: Some(second(2, 0.5)),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    run.send(Command::SetNext(Some(second(3, 0.25))));
    let mut gains = vec![];
    loop {
        match run.next() {
            // libmpv may have gone on to the one it had. Then that one's gain holds, and the new one may follow it.
            Event::Advanced { to, .. } => gains.push(if to == S(2) { 0.5 } else { 0.25 }),
            Event::Ended(_) => break,
            _ => {}
        }
    }
    assert!(!gains.is_empty(), "nothing followed");
    let played = run.samples();
    assert_eq!(played.len(), RATE * (1 + gains.len()), "{gains:?}");
    same(&played[..RATE], &tone[..RATE], 1.0);
    for (song, gain) in played[RATE..].chunks(RATE).zip(gains) {
        same(song, &tone[RATE..], gain);
    }
}

/// REQ-SND-03.
#[test]
fn the_gain_holds_from_the_first_sample_to_the_last() {
    let tone = tone(2 * RATE);
    let run = Run::into_file();
    let half = Item { gain_db: 20.0 * f64::log10(0.5), ..item(2, flac(&tone[RATE..])) };
    run.send(Command::Load {
        current: item(1, flac(&tone[..RATE])),
        next: Some(half),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    while run.next() != Event::Ended(S(2)) {}
    let played = run.samples();
    same(&played[..RATE], &tone[..RATE], 1.0);
    same(&played[RATE..], &tone[RATE..], 0.5);
}

#[test]
fn starts_and_seeks_to_the_place() {
    let tone = tone(3 * RATE);
    let run = Run::into_file();
    run.send(Command::Load {
        current: item(1, flac(&tone)),
        next: None,
        at_ms: 1_500,
        fades_in: false,
        why: Why::Pressed,
    });
    while run.next() != Event::Ended(S(1)) {}
    let (played, place) = (run.samples(), RATE * 3 / 2);
    let early = early(played.len(), tone.len() - place);
    same(&played, &tone[place - early..], 1.0);

    // In real time. The seek comes before the song is open.
    let run = Run::new(|_| Output::Silent);
    run.send(Command::Load {
        current: item(1, flac(&tone)),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    run.send(Command::Seek { ms: 2_000 });
    let places = run.events.iter().filter_map(|event| match event {
        Event::Place { ms, .. } => Some(ms),
        _ => None,
    });
    // Without the seek the second one is about a second. With it there may be only one.
    assert!(places.take(2).any(|ms| (1_990..2_900).contains(&ms)));
}

/// REQ-SND-08: from silence to the full level, and from then on every sample as it is, also in the next song.
#[test]
fn a_song_comes_up_from_silence() {
    let tone = tone(4 * RATE);
    let run = Run::into_file();
    let [one, two] = [&tone[..3 * RATE], &tone[3 * RATE..]].map(flac);
    run.send(Command::Load {
        current: item(1, one),
        next: Some(item(2, two)),
        at_ms: 1_500,
        fades_in: true,
        why: Why::Pressed,
    });
    while run.next() != Event::Ended(S(2)) {}
    let (played, expected) = (run.samples(), &tone[RATE * 3 / 2..]);
    let early = early(played.len(), expected.len());
    let (played, up) = (&played[early..], RATE * 150 / 1_000);
    same(&played[up + 1..], &expected[up + 1..], 1.0);
    for (at, (played, expected)) in played.iter().zip(expected).enumerate().take(up) {
        let expected = f32::from(expected[0]) / 32_768.0 * at as f32 / up as f32;
        assert!((played[0] - expected).abs() < 1e-3, "{at}: {} and not {expected}", played[0]);
    }
}

#[test]
fn another_next_song_takes_the_place_of_the_first() {
    let tone = tone(6 * RATE);
    let run = Run::into_file();
    let [one, wrong, right] = [&tone[..4 * RATE], &tone[..RATE], &tone[4 * RATE..]].map(flac);
    let (gate, bytes) = (Gate::default(), one.len());
    let one = gate.hold(item(1, one), bytes);
    run.send(Command::Load {
        current: one,
        next: Some(item(2, wrong)),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    run.send(Command::SetNext(Some(item(3, right))));
    loop {
        match run.next() {
            Event::NextIs(_) => gate.open(),
            Event::Ended(start) => break assert_eq!(start, S(3)),
            _ => {}
        }
    }
    same(&run.samples(), &tone, 1.0);
}

/// REQ-SND-04: a broken stream is no end of the song, and the next song does not start.
#[test]
fn a_broken_stream_is_told_with_its_place() {
    let tone = tone(4 * RATE);
    let file = flac(&tone);
    let half = file.len() / 2;
    let run = Run::new(|_| Output::Silent);
    let broken = broken_item(1, file, half, Then::Fail);
    run.send(Command::Load {
        current: broken,
        next: Some(item(2, flac(&tone))),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    let Event::Failed { start, ms, reason } = run.next() else { panic!("it goes on") };
    assert_eq!((start, reason), (S(1), Reason::Broken));
    // The player notes its place once a second, so the place is up to a second old.
    assert!((500..2_500).contains(&ms), "{ms}");
    assert!(run.events.recv_timeout(Duration::from_millis(500)).is_err(), "it is empty now");
}

#[test]
fn a_song_that_could_not_be_read_ahead_still_plays_to_its_end() {
    let run = Run::new(|_| Output::Silent);
    let song = Memory { bytes: Arc::new(flac(&tone(RATE))), until: usize::MAX, then: Then::End, sized: true };
    let until = song.bytes.len();
    let media = FailsOnce { song: Memory { until, ..song }, opened: AtomicU64::new(0) };
    let next = Item { start: S(2), media: Arc::new(media), gain_db: 0.0 };
    run.send(Command::Load {
        current: item(1, flac(&tone(RATE))),
        next: Some(next),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    assert_eq!(run.next(), Event::Advanced { from: S(1), to: S(2) });
    assert_eq!(run.next(), Event::Sounding(S(2)));
    assert_eq!(run.next(), Event::Ended(S(2)));
}

/// A song with a name, that counts how often it is opened.
struct Named {
    name: &'static str,
    is_flac: bool,
    song: Memory,
    opened: Arc<AtomicU64>,
}

impl Media for Named {
    fn song(&self) -> Option<&str> {
        Some(self.name)
    }

    fn suffix(&self) -> Option<&str> {
        Some(if self.is_flac { "flac" } else { "mp3" })
    }

    fn open(&self) -> Box<dyn Stream> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.song.open()
    }
}

/// The song that plays before Next.
fn before_next(file: Vec<u8>, is_flac: bool) -> Item {
    let song = Memory { until: file.len(), bytes: Arc::new(file), then: Then::End, sized: true };
    let media = Named { name: "so_1", is_flac, song, opened: Arc::default() };
    Item { start: S(1), media: Arc::new(media), gain_db: 0.0 }
}

fn named(start: u64, file: &[u8], until: usize, then: Then) -> (Item, Arc<AtomicU64>) {
    let opened = Arc::default();
    let song = Memory { bytes: Arc::new(file.to_vec()), until, then, sized: true };
    let media = Arc::new(Named { name: "so_2", is_flac: true, song, opened: Arc::clone(&opened) });
    (Item { start: S(start), media, gain_db: 0.0 }, opened)
}

fn wait_until(is_so: impl Fn() -> bool) {
    let begun = std::time::Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < Duration::from_secs(10), "it does not happen");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Next to the song that was read ahead goes on with that, under the new start.
#[test]
fn next_does_not_open_the_song_again() {
    let file = flac(&tone(RATE));
    let run = Run::new(|_| Output::Silent);
    let (ahead, opened) = named(2, &file, file.len(), Then::End);
    run.send(Command::Load {
        current: before_next(flac(&tone(20 * RATE)), true),
        next: Some(ahead),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    wait_until(|| opened.load(Ordering::SeqCst) == 1);
    let (pressed, again) = named(3, &file, file.len(), Then::End);
    run.send(Command::Load { current: pressed, next: None, at_ms: 0, fades_in: false, why: Why::Pressed });
    assert_eq!(run.next(), Event::Sounding(S(3)));
    assert_eq!(run.next(), Event::Ended(S(3)));
    assert_eq!((opened.load(Ordering::SeqCst), again.load(Ordering::SeqCst)), (1, 0));
}

/// libmpv reads ahead with the options of the song that plays, and a FLAC has one of its own for seeks. So a FLAC after
/// another format would lack it, and another format after a FLAC would have it.
#[test]
fn next_to_another_format_opens_the_song_again() {
    let file = flac(&tone(RATE));
    let of = |start, is_flac| {
        let opened = Arc::<AtomicU64>::default();
        let song = Memory { bytes: Arc::new(file.clone()), until: file.len(), then: Then::End, sized: true };
        let media = Named { name: "so_2", is_flac, song, opened: opened.clone() };
        (Item { start: S(start), media: Arc::new(media), gain_db: 0.0 }, opened)
    };
    for (before, after, opens) in [(false, true, 1), (true, false, 1), (true, true, 0), (false, false, 0)] {
        let run = Run::new(|_| Output::Silent);
        let (ahead, opened) = of(2, after);
        let playing = before_next(flac(&tone(20 * RATE)), before);
        run.send(Command::Load {
            current: playing,
            next: Some(ahead),
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        assert_eq!(run.next(), Event::Sounding(S(1)));
        wait_until(|| opened.load(Ordering::SeqCst) == 1);
        let (pressed, again) = of(3, after);
        run.send(Command::Load {
            current: pressed,
            next: None,
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        assert_eq!(run.next(), Event::Sounding(S(3)));
        assert_eq!(again.load(Ordering::SeqCst), opens, "FLAC before: {before}, after: {after}");
    }
}

/// The join itself keeps what was read ahead, whatever the formats are, and loses nothing.
#[test]
fn songs_of_two_formats_join_exactly() {
    let tone = tone(2 * RATE);
    let mp3 = include_bytes!("songs/stereo-44.mp3");
    for is_flac_first in [true, false] {
        let make = |start, is_flac: bool| {
            let bytes = Arc::new(if is_flac { flac(&tone) } else { mp3.to_vec() });
            let opened = Arc::<AtomicU64>::default();
            let song = Memory { until: bytes.len(), bytes, then: Then::End, sized: true };
            let media = Named { name: "so", is_flac, song, opened: opened.clone() };
            (Item { start: S(start), media: Arc::new(media), gain_db: 0.0 }, opened)
        };
        let run = Run::into_file();
        let ((first, _), (second, opened)) = (make(1, is_flac_first), make(2, !is_flac_first));
        run.send(Command::Load {
            current: first,
            next: Some(second),
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        while run.next() != Event::Ended(S(2)) {}
        assert_eq!(opened.load(Ordering::SeqCst), 1, "FLAC first: {is_flac_first}");
        let samples = run.samples();
        assert_eq!(samples.len(), tone.len() + LENGTH, "FLAC first: {is_flac_first}");
        let from = if is_flac_first { 0 } else { LENGTH };
        same(&samples[from..from + tone.len()], &tone, 1.0);
    }
}

/// What was read ahead broke off in an outage. Next asks for the song again.
#[test]
fn next_does_not_take_a_broken_song() {
    let file = flac(&tone(2 * RATE));
    let run = Run::new(|_| Output::Silent);
    let (ahead, opened) = named(2, &file, file.len() / 2, Then::Fail);
    run.send(Command::Load {
        current: before_next(flac(&tone(20 * RATE)), true),
        next: Some(ahead),
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    wait_until(|| opened.load(Ordering::SeqCst) == 1);
    // Until it is read up to the break.
    std::thread::sleep(Duration::from_millis(500));
    let (pressed, again) = named(3, &file, file.len(), Then::End);
    run.send(Command::Load { current: pressed, next: None, at_ms: 0, fades_in: false, why: Why::Pressed });
    assert_eq!(run.next(), Event::Sounding(S(3)));
    assert_eq!(run.next(), Event::Ended(S(3)));
    assert_eq!(again.load(Ordering::SeqCst), 1);
}

#[test]
fn what_is_no_sound_is_unplayable() {
    let run = Run::into_file();
    run.send(Command::Load {
        current: item(1, vec![7; 50_000]),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Failed { start: S(1), ms: 0, reason: Reason::Unplayable });
}

/// Next must not wait for a network that says nothing, and neither must quitting.
#[test]
fn a_hanging_stream_holds_nothing_up() {
    let file = flac(&tone(RATE));
    let run = Run::new(|_| Output::Silent);
    let begun = std::time::Instant::now();
    run.send(Command::Load {
        current: broken_item(1, file.clone(), 100, Then::Hang),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    std::thread::sleep(Duration::from_millis(200));
    run.send(Command::Load {
        current: item(2, file.clone()),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(2)));
    run.send(Command::Load {
        current: broken_item(3, file, 100, Then::Hang),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    std::thread::sleep(Duration::from_millis(200));
    drop(run);
    assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
}

/// The read ahead broke in an outage. A seek past that place reads the rest, so the song is whole again.
#[test]
fn a_seek_past_a_break_plays_to_the_end() {
    let run = Run::new(|_| Output::Silent);
    let file = flac(&tone(10 * RATE));
    let half = file.len() / 2;
    let next = Some(item(2, flac(&tone(RATE))));
    run.send(Command::Load {
        current: broken_item(1, file, half, Then::FailOnce),
        next,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    // Long enough for the read ahead to come to the break.
    std::thread::sleep(Duration::from_secs(1));
    run.send(Command::Seek { ms: 8_000 });
    assert_eq!(run.next(), Event::Advanced { from: S(1), to: S(2) });
}

#[test]
fn stop_is_silent_and_says_nothing() {
    let run = Run::new(|_| Output::Silent);
    run.send(Command::Volume { level: 0.5, muted: true });
    run.send(Command::Load {
        current: item(1, flac(&tone(RATE))),
        next: None,
        at_ms: 0,
        fades_in: false,
        why: Why::Pressed,
    });
    assert_eq!(run.next(), Event::Sounding(S(1)));
    run.send(Command::Stop);
    std::thread::sleep(Duration::from_millis(100));
    while run.events.try_recv().is_ok() {}
    assert!(run.events.recv_timeout(Duration::from_millis(1_500)).is_err());
}

/// The next song comes in the instant the last one ends: it plays, or the end is told, but it is never silent.
#[test]
fn a_next_song_at_the_very_end_is_not_lost() {
    let song = flac(&tone(RATE / 2));
    for round in 0..100 {
        let run = Run::into_file();
        run.send(Command::Load {
            current: item(1, song.clone()),
            next: None,
            at_ms: 0,
            fades_in: false,
            why: Why::Pressed,
        });
        assert_eq!(run.next(), Event::Sounding(S(1)));
        std::thread::sleep(Duration::from_micros(round * 100));
        run.send(Command::SetNext(Some(item(2, song.clone()))));
        while !matches!(run.next(), Event::Ended(_)) {}
    }
}

/// Comes no faster than so many bytes a second.
struct Slow {
    song: Memory,
    rate: u64,
}

struct SlowReader {
    song: Box<dyn Stream>,
    rate: u64,
}

impl Media for Slow {
    fn open(&self) -> Box<dyn Stream> {
        Box::new(SlowReader { song: self.song.open(), rate: self.rate })
    }
}

impl Stream for SlowReader {
    fn size(&mut self) -> Option<u64> {
        self.song.size()
    }

    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.song.read(buffer)?;
        std::thread::sleep(Duration::from_micros(read as u64 * 1_000_000 / self.rate));
        Ok(read)
    }

    fn seek(&mut self, to: u64) -> io::Result<()> {
        self.song.seek(to)
    }

    fn canceller(&self) -> Arc<dyn Fn() + Send + Sync> {
        self.song.canceller()
    }
}

/// The core takes a place that stands still for a missing sound output, and the slider would jump back.
#[test]
fn a_slow_seek_does_not_tell_the_old_place() {
    let bytes = flac(&tone(RATE * 20));
    let (until, rate) = (bytes.len(), bytes.len() as u64 / 20 * 13 / 10);
    let song = Memory { bytes: Arc::new(bytes), until, then: Then::End, sized: true };
    let run = Run::new(|_| Output::Silent);
    let current = Item { start: S(1), media: Arc::new(Slow { song, rate }), gain_db: 0.0 };
    run.send(Command::Load { current, next: None, at_ms: 0, fades_in: false, why: Why::Pressed });
    while run.next() != Event::Sounding(S(1)) {}
    std::thread::sleep(Duration::from_millis(1_300));
    run.send(Command::Seek { ms: 15_000 });
    std::thread::sleep(Duration::from_millis(100));
    while run.events.try_recv().is_ok() {}
    let first = run.events.iter().find(|event| matches!(event, Event::Place { .. }));
    // A few milliseconds more when this computer is busy.
    assert!(matches!(first, Some(Event::Place { ms: 15_000..15_500, .. })), "{first:?}");
}

#[test]
fn the_version_is_a_number() {
    let version = segno_player_mpv::libmpv_version().unwrap();
    assert!(
        version.starts_with("0.") && version.split('.').all(|part| part.parse::<u32>().is_ok()),
        "{version}"
    );
}
