//! The computer's sleep (REQ-DSK-05, REQ-DSK-06) and its network.

use std::{
    cell::{Cell, RefCell},
    os::fd::OwnedFd,
    rc::{Rc, Weak},
    time::Duration,
};

use gtk::{
    gio::{self, prelude::*},
    glib::variant::ToVariant,
    prelude::*,
};

use crate::{
    app::App,
    context::Context,
    state::{About, State},
    window::Window,
};

const LOGIN: &str = "org.freedesktop.login1";
/// The system waits 5 s for whoever holds its lock.
const LONGEST: Duration = Duration::from_millis(3_500);

/// Pauses before a sleep and connects again after it.
pub struct Sleep {
    app: Weak<App>,
    /// While it is held, the system waits before it sleeps.
    lock: RefCell<Option<OwnedFd>>,
    bus: RefCell<Option<gio::DBusConnection>>,
    signal: RefCell<Option<gio::SignalSubscription>>,
}

impl Sleep {
    pub fn new(app: &Rc<App>) -> Rc<Self> {
        let sleep = Rc::new(Self {
            app: Rc::downgrade(app),
            lock: RefCell::default(),
            bus: RefCell::default(),
            signal: RefCell::default(),
        });
        let watched = Rc::downgrade(&sleep);
        gio::bus_get(gio::BusType::System, gio::Cancellable::NONE, move |bus| {
            match (watched.upgrade(), bus) {
                (Some(sleep), Ok(bus)) => sleep.watch(bus),
                (_, Err(error)) => tracing::warn!(%error, "the system's sleep is not announced"),
                _ => {}
            }
        });
        sleep
    }

    fn watch(self: &Rc<Self>, bus: gio::DBusConnection) {
        let told = Rc::downgrade(self);
        let signal = bus.subscribe_to_signal(
            Some(LOGIN),
            Some("org.freedesktop.login1.Manager"),
            Some("PrepareForSleep"),
            Some("/org/freedesktop/login1"),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                let sleeps = signal.parameters.child_value(0).get::<bool>().unwrap_or_default();
                _ = told.upgrade().map(|sleep| if sleeps { sleep.before() } else { sleep.after() });
            },
        );
        self.signal.replace(Some(signal));
        self.bus.replace(Some(bus));
        self.hold();
    }

    fn hold(self: &Rc<Self>) {
        let Some(bus) = self.bus.borrow().clone() else { return };
        let held = Rc::downgrade(self);
        bus.call_with_unix_fd_list(
            Some(LOGIN),
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "Inhibit",
            Some(&("sleep", crate::names::APP_NAME, "Pauses the music", "delay").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            gio::UnixFDList::NONE,
            gio::Cancellable::NONE,
            move |answer| match answer.map(|(_, files)| files.and_then(|files| files.get(0).ok())) {
                Ok(lock) => _ = held.upgrade().map(|sleep| sleep.lock.replace(lock)),
                Err(error) => tracing::warn!(%error, "the system will not wait before it sleeps"),
            },
        );
    }

    /// Waits here: once the lock is gone, the system may stand still at any moment.
    fn before(&self) {
        if let Some(context) = self.app.upgrade().and_then(|app| app.running())
            && !context.client.sleep(LONGEST)
        {
            tracing::warn!("Segno did not confirm the pause before the sleep");
        }
        self.lock.take();
    }

    fn after(self: &Rc<Self>) {
        _ = self.app.upgrade().and_then(|app| app.running()).map(|context| context.client.woke());
        self.hold();
    }
}

/// Another network, or the same one again: no need to wait for the next try.
pub fn follow_network(app: &Rc<App>) {
    let app = Rc::downgrade(app);
    let monitor = gio::NetworkMonitor::default();
    monitor.connect_network_changed(move |_, available| {
        if available {
            _ = app.upgrade().and_then(|app| app.running()).map(|context| context.client.woke());
        }
    });
}

/// While music plays here, the computer stays awake.
pub struct Awake {
    application: adw::Application,
    cookie: Cell<u32>,
}

impl Awake {
    pub fn new(context: &Rc<Context>, application: &adw::Application) -> Rc<Self> {
        let awake = Rc::new(Self { application: application.clone(), cookie: Cell::default() });
        if let Some(window) = context.window.upgrade() {
            let follow = Rc::downgrade(&awake);
            context.state.on(About::Live, &window, move |window, state| {
                _ = follow.upgrade().map(|awake| awake.follow(window, state));
            });
        }
        awake
    }

    fn follow(&self, window: &Window, state: &State) {
        let plays = state.plays_here();
        if plays && self.cookie.get() == 0 {
            let flags = gtk::ApplicationInhibitFlags::SUSPEND;
            self.cookie.set(self.application.inhibit(Some(window), flags, Some("Playing music")));
        } else if !plays {
            self.release();
        }
    }

    fn release(&self) {
        let cookie = self.cookie.take();
        if cookie != 0 {
            self.application.uninhibit(cookie);
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.release();
    }
}
