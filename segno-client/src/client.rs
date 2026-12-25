//! The border between the core and an app: plain data only, and nothing here blocks except `quit` and `sleep`.

use std::{
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc as blocking,
    },
    thread,
    time::Duration,
};

use tokio::sync::mpsc;

use crate::{
    api::LiveView,
    clock::Clock,
    colour::{Colour, Showing},
    driver::{self, Input},
    http::Http,
    library::{EarlierQueue, Library, Versions},
    machine::{
        Facts, Steady,
        holder::Here,
        lane::{Notice, Outcome, Press, PressId},
        link::Connection,
        live::Anchor,
    },
    player::{self, Player},
    songs::SongMap,
};

#[derive(Debug, Clone)]
pub enum Update {
    Connection(Connection),
    /// What plays, where, and on which devices. The place moves on by itself: see `Anchor::position`.
    Live {
        view: Arc<LiveView>,
        place: Option<Anchor>,
        /// What this computer plays. It is ahead of the view by a moment, and by more while Segno cannot be reached.
        here: Option<Here>,
        facts: Facts,
    },
    Notice(Notice),
    /// What became of a press. Each gets exactly one as long as the core runs, after the `Live` or the `Notice` that
    /// belongs to it. The app then drops its own picture of the press and shows the live view.
    Pressed {
        id: PressId,
        outcome: Outcome,
    },
    /// Whether this app and Segno fit together (REQ-SES-09). It comes when that changes; until the first one they fit.
    /// For `Why::WrongVersion` it comes before the `Connection`.
    Versions(Versions),
    /// Something in the library or about it changed: the visible page is to be read again.
    ReadPageAgain,
    /// The songs of the live queue, by id, and the ids of those that are gone from the library. The list may be a newer
    /// one already: a song that is in neither has not been read yet, and comes with the next of these.
    Songs {
        songs: Arc<SongMap>,
        missing: Arc<[String]>,
    },
    /// The user's queues, the last one played first (REQ-QUE-05). It comes after the start and after every change, so
    /// that a menu can show the last one at once. Offline the last one stays.
    Queues(Arc<[EarlierQueue]>),
    /// The one colour of the window (REQ-COL-01).
    Colour(Colour),
    /// The stars of an album, on whatever page they are.
    Rated {
        album_id: String,
        rating: u8,
    },
    /// The volume of this computer, from 0 to 1, as it was left the last time.
    Volume {
        level: f64,
        muted: bool,
    },
}

/// Whose music it is, and where the core keeps its files.
#[derive(Debug, Clone)]
pub struct Account {
    /// For what has to last.
    pub folder: PathBuf,
    /// For what can be read again.
    pub cache: PathBuf,
    pub server_id: String,
    pub user_id: String,
}

/// Takes the events of a player, on any thread.
pub type Tell = Box<dyn Fn(player::Event) + Send>;

/// The running core. It works on threads of its own and ends with `quit`, or when this is dropped.
pub struct Client {
    inputs: mpsc::UnboundedSender<Input>,
    clock: Arc<dyn Clock>,
    library: Library,
    presses: AtomicU64,
}

/// The core's updates, in order.
pub struct Updates(mpsc::UnboundedReceiver<Update>);

impl Updates {
    /// `None` after the core has ended. It works in any event loop.
    pub async fn next(&mut self) -> Option<Update> {
        self.0.recv().await
    }
}

impl Drop for Client {
    /// Whoever wants to wait for the end calls `quit` before.
    fn drop(&mut self) {
        let (done, _) = blocking::channel();
        let _ = self.inputs.send(Input::Quit(done));
    }
}

impl Client {
    /// `http` carries the token of a signed-in session.
    ///
    /// `player` is made with the function that gets its events. Without one this computer is a remote only.
    pub fn start(
        http: Http,
        account: Account,
        clock: Arc<dyn Clock>,
        player: impl FnOnce(Tell) -> Option<Box<dyn Player>>,
    ) -> std::io::Result<(Self, Updates)> {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let (inputs, receiver) = mpsc::unbounded_channel();
        let (sender, updates) = mpsc::unbounded_channel();
        let heard = inputs.clone();
        let player = player(Box::new(move |event| _ = heard.send(Input::Player(event))));
        let http = if player.is_some() { http } else { http.without_player() };
        let seed = RandomState::new().hash_one(0);
        let covers = account.cache.join("covers");
        let library = Library::new(http.separate(), covers, runtime.handle().clone(), inputs.clone());
        let driver = driver::run(library.clone(), account, clock.clone(), seed, player, receiver, sender);
        thread::Builder::new().name("segno-client".into()).spawn(move || runtime.block_on(driver))?;
        Ok((Self { inputs, clock, library, presses: AtomicU64::new(0) }, Updates(updates)))
    }

    /// Never blocks. `Update::Pressed` says what became of it. Call this on the thread that takes the updates: on another
    /// one that update can be there before the app knows the id.
    pub fn press(&self, press: Press) -> PressId {
        let id = PressId(self.presses.fetch_add(1, Ordering::Relaxed) + 1);
        let _ = self.inputs.send(Input::Press(id, press));
        id
    }

    /// What pages read.
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// The page in front has changed. That is all a page does about colour.
    pub fn showing(&self, showing: Showing) {
        let _ = self.inputs.send(Input::Showing(showing));
    }

    /// Sets the stars of an album, or clears them with 0. `was` is what the user saw.
    pub fn rate(&self, album_id: &str, rating: u8, was: u8) {
        let _ = self.inputs.send(Input::Rate { album_id: album_id.into(), rating, was });
    }

    /// Try Again on the page that says Segno cannot be reached.
    pub fn connect(&self) {
        let _ = self.inputs.send(Input::Connect);
    }

    /// The volume of this computer, from 0 to 1.
    pub fn volume(&self, level: f64, muted: bool) {
        let _ = self.inputs.send(Input::Volume { level, muted });
    }

    /// The network came back, or the computer woke from a sleep that `sleep` was called for.
    pub fn woke(&self) {
        let _ = self.inputs.send(Input::Woke);
    }

    /// The time `Anchor::position` wants.
    pub fn steady_now(&self) -> Steady {
        self.clock.steady()
    }

    /// Pauses what plays here before the computer sleeps, and waits until Segno knows, `longest` at most.
    pub fn sleep(&self, longest: Duration) -> bool {
        self.wait(longest, Input::Sleep)
    }

    /// Ends the core and waits for it, `longest` at most. Says whether it finished in that time.
    pub fn quit(&self, longest: Duration) -> bool {
        self.wait(longest, Input::Quit)
    }

    fn wait(&self, longest: Duration, input: impl FnOnce(blocking::Sender<()>) -> Input) -> bool {
        let (done, wait) = blocking::channel();
        let _ = self.inputs.send(input(done));
        // A core that has ended already drops `done`, which also ends the wait.
        !matches!(wait.recv_timeout(longest), Err(blocking::RecvTimeoutError::Timeout))
    }
}
