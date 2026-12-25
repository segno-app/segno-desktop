//! From the start to the end: one window, one sign-in at a time.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{gio, glib};
use segno_client::{
    client::{self, Client, Update, Updates},
    clock::SystemClock,
    device::Device,
    http::Http,
    library::Versions,
    machine::{
        lane::{Notice, Press},
        link::{Connection, Why},
    },
    player::Player,
    secret::Secret,
    session::{self, SignInError, SignedOut},
};
use segno_player_mpv::{MpvPlayer, Output};

use crate::{
    context::{Context, Skips},
    desktop::{
        computer,
        media::Media,
        outputs::OutputWatch,
        secrets,
        sleep::{self, Awake, Sleep},
    },
    idle::{Idle, Now},
    names,
    pages::{
        Section,
        sign_in::{Row, SignIn},
    },
    pictures::Pictures,
    preferences, queue,
    settings::{Account, Settings},
    shell::Shell,
    state::State,
    theme::Theme,
    window::Window,
    words,
};

/// So long the end waits for Segno to know what was played (REQ-DSK-04).
const LAST_WORDS: Duration = Duration::from_millis(2_500);
/// What a development build says to any other server (REQ-QLT-05).
const TEST_SERVERS_ONLY: &str = "A development build signs in to test servers only.";
const NOT_AN_ADDRESS: &str = "This is not a server address.\nExample: https://music.example:7440";

pub struct App {
    pub application: adw::Application,
    settings: Settings,
    device: Device,
    window: RefCell<Option<Window>>,
    theme: RefCell<Option<Rc<Theme>>>,
    context: RefCell<Option<Rc<Context>>>,
    media: RefCell<Option<Rc<Media>>>,
    awake: RefCell<Option<Rc<Awake>>>,
    outputs: RefCell<Option<Rc<OutputWatch>>>,
    sleep: RefCell<Option<Rc<Sleep>>>,
    /// The signed-in session, to end it with.
    http: RefCell<Option<Http>>,
    /// Counts the sessions, so that nothing late of an earlier one is taken.
    session: Cell<u32>,
}

pub fn run() -> glib::ExitCode {
    let application = adw::Application::builder().application_id(names::APP_ID).build();
    let app: Rc<RefCell<Option<Rc<App>>>> = Rc::default();
    let started = app.clone();
    application.connect_startup(move |application| {
        started.replace(Some(App::new(application)));
    });
    let activated = app.clone();
    application.connect_activate(move |_| {
        // A second start ends here too (REQ-DSK-02).
        if let Some(app) = &*activated.borrow() {
            app.show();
        }
    });
    application.connect_shutdown(move |_| {
        if let Some(app) = app.take() {
            app.end();
        }
    });
    application.run()
}

impl App {
    fn new(application: &adw::Application) -> Rc<Self> {
        gtk::Window::set_default_icon_name(names::ICON);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/io/github/segno_app/Segno/icons");
        }
        let settings = Settings::open();
        let device = computer::device(&settings.get().install_id);
        let app = Rc::new(Self {
            application: application.clone(),
            settings,
            device,
            window: RefCell::default(),
            theme: RefCell::default(),
            context: RefCell::default(),
            media: RefCell::default(),
            awake: RefCell::default(),
            outputs: RefCell::default(),
            sleep: RefCell::default(),
            http: RefCell::default(),
            session: Cell::default(),
        });
        app.add_actions();
        app.sleep.replace(Some(Sleep::new(&app)));
        sleep::follow_network(&app);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            let ended = Rc::downgrade(&app);
            glib_unix::unix_signal_add_local(signal, move || {
                // The display may be gone in a moment and GTK with it, so this waits here (architecture 9.3).
                if let Some(app) = ended.upgrade() {
                    app.end();
                    app.application.quit();
                }
                glib::ControlFlow::Break
            });
        }
        app
    }

    fn end(&self) {
        if let Some(window) = &*self.window.borrow() {
            window.remember(&self.settings);
        }
        self.media.take();
        self.awake.take();
        self.outputs.take();
        if let Some(context) = self.context.take()
            && !context.client.quit(LAST_WORDS)
        {
            tracing::warn!("Segno did not confirm the end in time");
        }
    }

    fn show(self: &Rc<Self>) {
        if let Some(window) = &*self.window.borrow() {
            return window.present();
        }
        let window = Window::new(self, &self.settings);
        // In the pages of a dialog the same keys are the dialog's own.
        let app = Rc::downgrade(self);
        window.connect_visible_dialog_notify(move |window| {
            let back = app.upgrade().and_then(|app| app.application.lookup_action("back"));
            let back = back.and_downcast::<gio::SimpleAction>();
            _ = back.map(|back| back.set_enabled(window.visible_dialog().is_none()));
        });
        preferences::leave_keys_to_text(&window, &self.application);
        let theme = Theme::new(&window, window.backdrop());
        theme.show_brand();
        self.theme.replace(Some(theme));
        let closed = Rc::downgrade(self);
        window.connect_close_request(move |window| {
            if let Some(app) = closed.upgrade() {
                // The music goes on in a minimised window (REQ-DSK-03).
                let state = app.running().map(|context| context.state.clone());
                let plays = state.is_some_and(|state| state.plays_here());
                if plays && app.settings.get().keep_playing {
                    window.minimize();
                    return glib::Propagation::Stop;
                }
                window.remember(&app.settings);
                app.window.take();
                app.application.quit();
            }
            glib::Propagation::Proceed
        });
        self.window.replace(Some(window.clone()));
        self.watch_input(&window);
        window.present();
        self.begin();
    }

    /// Now Playing opens by itself after a while without input (REQ-QUE-11).
    fn watch_input(self: &Rc<Self>, window: &Window) {
        let after = names::test_setting("SEGNO_APP_IDLE").and_then(|seconds| seconds.parse().ok());
        let idle = Rc::new(Idle::new(after.map(Duration::from_secs)));
        let events = gtk::EventControllerLegacy::new();
        events.set_propagation_phase(gtk::PropagationPhase::Capture);
        let input = idle.clone();
        events.connect_event(move |_, event| {
            use gtk::gdk::EventType::{EnterNotify, LeaveNotify, MotionNotify};
            // A pointer that only moves asks for nothing.
            if !matches!(event.event_type(), MotionNotify | EnterNotify | LeaveNotify) {
                input.input(Instant::now());
            }
            glib::Propagation::Proceed
        });
        window.add_controller(events);
        let app = Rc::downgrade(self);
        glib::timeout_add_seconds_local(2, move || {
            let Some(app) = app.upgrade() else { return glib::ControlFlow::Break };
            let (Some(window), Some(shell), Some(context)) = (app.window(), app.shell(), app.running())
            else {
                return glib::ControlFlow::Continue;
            };
            let state = &context.state;
            let now = Now {
                may: app.settings.get().opens_now_playing
                    && state.plays()
                    && state.now().is_some()
                    && state.connection() == Some(Connection::Online)
                    && !shell.shows_now_playing()
                    // Minimised, or on another workspace.
                    && !window.is_suspended(),
                active: window.is_active(),
                busy: window.has_dialog_or_menu(),
            };
            if idle.is_due(Instant::now(), now) {
                shell.show_now_playing(true);
            }
            glib::ControlFlow::Continue
        });
    }

    fn shell(&self) -> Option<Shell> {
        self.window()?.shell()
    }

    fn window(&self) -> Option<Window> {
        self.window.borrow().clone()
    }

    // Signing in and out.

    /// With the token from the last time, or with the sign-in page.
    fn begin(self: &Rc<Self>) {
        if let Some(test) = names::test_setting("SEGNO_APP_SIGN_IN") {
            // user:password@address, for tests without a password store.
            if let Some(((user, password), address)) =
                test.rsplit_once('@').and_then(|(who, address)| Some((who.split_once(':')?, address)))
            {
                let keep = names::test_setting("SEGNO_APP_KEEP").is_some();
                self.sign_in(address, user, password, keep);
            }
            return;
        }
        let Some(account) = self.settings.get().account.clone() else { return self.ask(None) };
        let app = self.clone();
        glib::spawn_future_local(async move {
            match secrets::load(&account).await {
                Ok(Some(token)) => app.open(account, token),
                Ok(None) => app.ask(None),
                Err(error) => {
                    tracing::warn!(%error, "the password store");
                    app.ask(Some(("The password store is locked. Unlock it and try again.", Row::None)));
                }
            }
        });
    }

    /// The sign-in page.
    fn ask(self: &Rc<Self>, wrong: Option<(&str, Row)>) {
        let (address, user) = {
            let values = self.settings.get();
            (values.last_address.clone(), values.last_user.clone())
        };
        let app = Rc::downgrade(self);
        let page = SignIn::new(&address, &user, move |address, user, password| {
            _ = app.upgrade().map(|app| app.sign_in(address, user, password, true));
        });
        if let Some(window) = self.window() {
            window.show_sign_in(&page);
        }
        if let Some((words, row)) = wrong {
            page.fail(words, row);
        }
        self.theme.borrow().as_ref().inspect(|theme| theme.show_brand());
    }

    fn sign_in_page(&self) -> Option<SignIn> {
        self.window()?.sign_in_page()
    }

    fn sign_in(self: &Rc<Self>, address: &str, user: &str, password: &str, keep: bool) {
        let fail = |app: &Self, words: &str, row| match app.sign_in_page() {
            Some(page) => page.fail(words, row),
            None => tracing::error!(words, "cannot sign in"),
        };
        match Http::new(address, &self.device) {
            Ok(http) if !names::may_sign_in(http.address()) => {
                return fail(self, TEST_SERVERS_ONLY, Row::Address);
            }
            Ok(_) => {}
            Err(_) => return fail(self, NOT_AN_ADDRESS, Row::Address),
        }
        self.sign_in_page().inspect(|page| page.set_busy(true));
        let (address, user) = (address.to_owned(), user.trim().to_owned());
        let (password, device, app) = (Secret::new(password), self.device.clone(), self.clone());
        glib::spawn_future_local(async move {
            let work = async move { session::sign_in(&address, &user, &password, &device).await };
            let session = match session::apart(work).await {
                Some(Ok(session)) => session,
                Some(Err(error)) => {
                    let (words, row) = match error {
                        SignInError::Credentials => ("The user name or password is wrong.", Row::Password),
                        SignInError::TooManyAttempts => {
                            ("Too many attempts. Try again in a few minutes.", Row::None)
                        }
                        SignInError::Address => (NOT_AN_ADDRESS, Row::Address),
                        SignInError::NotSegno => ("There is no Segno server at this address.", Row::Address),
                        SignInError::AppTooOld => (words::APP_TOO_OLD, Row::None),
                        SignInError::ServerTooOld => (words::SERVER_TOO_OLD, Row::None),
                        SignInError::Failed(error) => {
                            tracing::warn!(%error, "signing in");
                            ("No Segno server answers at this address.", Row::Address)
                        }
                    };
                    return fail(&app, words, row);
                }
                None => return fail(&app, "Signing in failed. Try again.", Row::None),
            };
            let account = Account {
                address: session.address,
                server_id: session.server_id,
                server_name: session.server_name,
                user_id: session.user_id,
                user_name: session.user_name,
                device_id: session.device_id,
            };
            if keep && let Err(error) = secrets::save(&account, &session.token).await {
                tracing::warn!(%error, "the password store");
                // Without a place for the token there is no sign-in, so it must not stay valid either.
                if let Ok(http) = Http::new(&account.address, &app.device) {
                    let http = http.with_token(session.token);
                    session::apart(async move { session::sign_out(&http).await }).await;
                }
                return fail(&app, "The password store is locked. Unlock it and try again.", Row::None);
            }
            app.settings.change(|values| {
                values.last_address.clone_from(&account.address);
                values.last_user.clone_from(&account.user_name);
                values.account = keep.then(|| account.clone());
            });
            app.open(account, session.token);
        });
    }

    fn open(self: &Rc<Self>, account: Account, token: Secret) {
        let (Some(window), Some(theme)) = (self.window(), self.theme.borrow().clone()) else { return };
        window.wait();
        let Ok(http) = Http::new(&account.address, &self.device) else { return self.ask(None) };
        // A kept sign-in too: the setting may name other servers than when it was made.
        if !names::may_sign_in(http.address()) {
            return self.ask(Some((TEST_SERVERS_ONLY, Row::Address)));
        }
        let http = http.with_token(token);
        self.http.replace(Some(http.clone()));
        let place = client::Account {
            folder: names::data_folder(),
            cache: names::cache_folder(),
            server_id: account.server_id.clone(),
            user_id: account.user_id.clone(),
        };
        tracing::debug!("signed in");
        let silent = names::test_setting("SEGNO_APP_SILENT").is_some();
        let started = Client::start(http, place, Arc::new(SystemClock::default()), |tell| {
            let output = if silent { Output::Silent } else { Output::Desktop };
            match MpvPlayer::start(names::APP_NAME, &output, tell) {
                Ok(player) => Some(Box::new(player) as Box<dyn Player>),
                Err(error) => {
                    tracing::error!(%error, "the player");
                    None
                }
            }
        });
        let (client, updates) = match started {
            Ok(started) => started,
            Err(error) => {
                tracing::error!(%error, "the core");
                return window.say("The app could not start. The details are in its log");
            }
        };
        let context = Rc::new(Context {
            pictures: Pictures::new(client.library().clone()),
            client,
            settings: self.settings.clone(),
            state: State::new(&account.device_id),
            account,
            window: window.downgrade(),
            theme,
            stations: RefCell::default(),
            stations_asked: Cell::default(),
            disliked: RefCell::default(),
            skips: Skips::default(),
            deleted: RefCell::default(),
        });
        self.context.replace(Some(context.clone()));
        self.media.replace(Some(Media::new(&context, self.application.upcast_ref())));
        self.awake.replace(Some(Awake::new(&context, &self.application)));
        if !silent {
            let pauses = Rc::downgrade(&context);
            let lost = move || _ = pauses.upgrade().map(|context| context.press(Press::PauseHere));
            self.outputs.replace(Some(OutputWatch::new(lost)));
        }
        self.session.set(self.session.get() + 1);
        glib::spawn_future_local(self.clone().listen(Rc::downgrade(&context), updates, self.session.get()));
    }

    async fn listen(self: Rc<Self>, context: std::rc::Weak<Context>, mut updates: Updates, session: u32) {
        while let Some(update) = updates.next().await {
            let Some(context) = context.upgrade().filter(|_| self.session.get() == session) else { return };
            let connection =
                if let Update::Connection(connection) = &update { Some(*connection) } else { None };
            let versions = if let Update::Versions(versions) = &update { Some(*versions) } else { None };
            match context.state.take(update) {
                Some(Update::Notice(Notice::Disliked { album_id })) => context.confirm_dislike(&album_id),
                Some(Update::Notice(notice)) => {
                    // These are no answer to a press of the player.
                    if !matches!(notice, Notice::Skipped { .. } | Notice::NotRated | Notice::NotAdded(_)) {
                        context.end_skip();
                    }
                    context.say(&words::notice(&notice));
                }
                Some(Update::ReadPageAgain) => {
                    _ = self.shell().map(|shell| shell.read_again());
                    context.read_stations();
                }
                Some(Update::Colour(colour)) => {
                    self.theme.borrow().as_ref().inspect(|theme| theme.show(colour, &context.pictures));
                }
                _ => {}
            }
            context.learn_stations();
            context.follow_skip();
            versions.inspect(|versions| self.versions_changed(&context, *versions));
            connection.inspect(|connection| self.connection_changed(&context, *connection));
        }
    }

    /// The page and its banner follow the state. A screen reader says it here, once and wherever it stands.
    fn versions_changed(self: &Rc<Self>, context: &Rc<Context>, versions: Versions) {
        if let (Some(words), Some(window)) = (words::versions(versions), self.window()) {
            window.announce(words, gtk::AccessibleAnnouncementPriority::Medium);
        }
        // The app or Segno may be the older one now, for the same reason.
        if let Some(connection @ Connection::Unreachable(Why::WrongVersion)) = context.state.connection() {
            self.connection_changed(context, connection);
        }
    }

    fn connection_changed(self: &Rc<Self>, context: &Rc<Context>, connection: Connection) {
        if connection == Connection::Online {
            context.read_stations();
        }
        let Some(window) = self.window() else { return };
        match connection {
            Connection::Online => window.show_library(context),
            Connection::Connecting | Connection::Reconnecting => {}
            Connection::Unreachable(why) => {
                let address = context.account.address.split_once("://").map_or("", |(_, host)| host);
                let error = "Segno answers with an error. The app keeps trying by itself.";
                let words = match why {
                    Why::NoAnswer => "Segno is not answering. The app keeps trying by itself.",
                    Why::ServerError => error,
                    Why::WrongVersion => words::versions(context.state.versions()).unwrap_or(error),
                };
                window.show_unreachable(&format!("{}\n{words}", glib::markup_escape_text(address)));
            }
            Connection::SignedOut => self.signed_out(),
        }
    }

    /// Segno does not know the token any more.
    fn signed_out(self: &Rc<Self>) {
        self.forget();
        self.ask(Some(("This computer was signed out at Segno. Sign in again.", Row::None)));
    }

    fn forget(&self) {
        self.session.set(self.session.get() + 1);
        self.media.take();
        self.awake.take();
        self.outputs.take();
        self.http.take();
        self.context.take();
        // They belong to the account that is gone.
        if let Some(window) = self.window() {
            let dialogs = window.dialogs();
            let open: Vec<_> = (0..dialogs.n_items())
                .filter_map(|at| dialogs.item(at)?.downcast::<adw::Dialog>().ok())
                .collect();
            open.iter().for_each(adw::prelude::AdwDialogExt::force_close);
        }
        let account = self.settings.get().account.clone();
        self.settings.change(|values| values.account = None);
        if let Some(account) = account {
            glib::spawn_future_local(async move {
                if let Err(error) = secrets::delete(&account).await {
                    tracing::warn!(%error, "the password store");
                }
            });
        }
    }

    fn sign_out(self: &Rc<Self>) {
        let (Some(context), Some(http)) = (self.context.borrow().clone(), self.http.borrow().clone()) else {
            return;
        };
        let app = self.clone();
        glib::spawn_future_local(async move {
            // Pauses here, and sends what was played.
            if let Some(window) = app.window() {
                window.wait();
            }
            app.session.set(app.session.get() + 1);
            let ending = context.clone();
            glib::timeout_future(Duration::from_millis(50)).await;
            ending.client.quit(LAST_WORDS);
            let answer = session::apart(async move { session::sign_out(&http).await }).await;
            drop((context, ending));
            app.forget();
            app.ask(None);
            if answer != Some(SignedOut::Revoked)
                && let Some(window) = app.window()
            {
                window.say("Segno did not answer. This computer may still be signed in there");
            }
        });
    }

    // Actions.

    fn add_actions(self: &Rc<Self>) {
        let add = |name: &str, then: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let app = Rc::downgrade(self);
            action.connect_activate(move |_, _| _ = app.upgrade().map(|app| then(&app)));
            self.application.add_action(&action);
        };
        add("close", |app| _ = app.window().map(|window| window.close()));
        add("quit", |app| app.application.quit());
        add("sign-out", |app| {
            let then = Rc::downgrade(app);
            let sign_out = move || _ = then.upgrade().map(|app| app.sign_out());
            _ = app.running().map(|context| preferences::sign_out(&context, sign_out));
        });
        add("preferences", |app| _ = app.running().map(|context| preferences::preferences(&context)));
        add("shortcuts", |app| _ = app.window().map(|window| preferences::shortcuts(&window)));
        add("louder", |app| _ = app.running().map(|context| context.change_volume(0.05)));
        add("quieter", |app| _ = app.running().map(|context| context.change_volume(-0.05)));
        add("mute", |app| {
            let Some(context) = app.running().filter(|context| context.has_volume()) else { return };
            let (level, muted) = context.state.volume();
            context.client.volume(level, !muted);
        });
        add("home", |app| _ = app.shell().map(|shell| shell.go(Section::Home)));
        add("artists", |app| _ = app.shell().map(|shell| shell.go(Section::Artists)));
        add("albums", |app| _ = app.shell().map(|shell| shell.go(Section::Albums)));
        add("back", |app| _ = app.window().and_then(|window| window.free_shell()).map(|shell| shell.back()));
        add("new-queue", |app| _ = app.running().map(|context| context.press(Press::New)));
        add("save-queue", |app| {
            _ = app.running().map(|context| queue::save_as_playlist(&context));
        });
        add("about", |app| app.about());
        add("try-again", |app| _ = app.context.borrow().as_ref().map(|context| context.client.connect()));
        add("search", |app| _ = app.shell().map(|shell| shell.search()));
        add("play-pause", |app| _ = app.context.borrow().as_ref().map(|context| context.play_or_pause()));
        add("next", |app| _ = app.context.borrow().as_ref().map(|context| context.press(Press::Next)));
        add("previous", |app| {
            _ = app.context.borrow().as_ref().map(|context| context.press(Press::Previous))
        });
        add("now-playing", |app| {
            _ = app.shell().map(|shell| shell.show_now_playing(!shell.shows_now_playing()))
        });
        add("queue", |app| _ = app.shell().map(|shell| shell.toggle_queue()));
        add("current-song", |app| _ = app.shell().map(|shell| shell.show_current()));
        let keys = preferences::SHORTCUTS.iter().flat_map(|(_, keys)| *keys);
        for (action, key, _) in keys.filter(|(action, ..)| !action.is_empty()) {
            if !preferences::is_for_text(key) {
                self.application.set_accels_for_action(&format!("app.{action}"), &[key]);
            }
        }
        #[cfg(debug_assertions)]
        crate::driving::add_actions(self);
    }

    fn about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name(names::APP_NAME)
            .application_icon(names::ICON)
            .version(names::VERSION)
            .comments("Your music from your own Segno server.")
            .copyright("Copyright 2026 The Segno Authors")
            .license_type(gtk::License::Apache20)
            .build();
        about.present(self.window().as_ref());
    }

    pub fn shown_window(&self) -> Option<Window> {
        self.window()
    }

    pub fn running(&self) -> Option<Rc<Context>> {
        self.context.borrow().clone()
    }
}
