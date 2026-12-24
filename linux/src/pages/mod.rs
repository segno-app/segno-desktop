//! The pages between the title bar and the player bar. Each reads what it shows and says whose colour it has.

pub mod album;
pub mod albums;
pub mod artist;
pub mod artists;
pub mod home;
pub mod play_button;
pub mod playlist;
pub mod search;
pub mod sign_in;

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, glib};
use segno_client::{
    colour::Showing,
    library::{ReadError, Reading, Start},
};

use crate::{context::Goto, shell::Shell, thing::Thing, widgets::cover::CoverView, words};

/// Below this width a page has one column. It grows with the desktop's text, as the window's breakpoints do.
pub const NARROW_SP: f64 = 780.0;

/// Whether a page this wide has one column. A page goes by its own width, so an open queue counts.
pub fn is_narrow(widget: &impl IsA<gtk::Widget>, width: i32) -> bool {
    f64::from(width) < adw::LengthUnit::Sp.to_px(NARROW_SP, Some(&widget.settings()))
}

/// At the sides of a wide page.
pub const MARGIN: i32 = 24;

/// At the sides of a page this wide.
pub fn margin(widget: &impl IsA<gtk::Widget>, width: i32) -> i32 {
    match () {
        () if width < 450 => 12,
        () if is_narrow(widget, width) => 18,
        () => MARGIN,
    }
}

/// The parts of the library in the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Section {
    #[default]
    Home,
    Artists,
    Albums,
}

impl Section {
    pub const ALL: [Self; 3] = [Self::Home, Self::Artists, Self::Albums];

    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Artists => "Artists",
            Self::Albums => "Albums",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Home => "go-home-symbolic",
            Self::Artists => "segno-artists-symbolic",
            Self::Albums => "segno-albums-symbolic",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.name() == name)
    }
}

/// What a page is made of.
pub trait Content {
    fn widget(&self) -> gtk::Widget;
    fn frame(&self) -> &Frame;
    /// Reads again what it shows. What is there stays until the answer comes.
    fn read(self: Rc<Self>);
    fn showing(&self) -> Showing {
        Showing::Playing
    }
    /// What it will show is known in part already, from where it was opened.
    fn expect(&self, _: &Thing) {}
    /// The large one, to which the cover travels that was pressed.
    fn cover(&self) -> Option<CoverView> {
        None
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Page {
        pub content: OnceCell<Rc<dyn Content>>,
        /// `None`: the one that is marked already stays so.
        pub section: Cell<Option<Section>>,
        pub shows: RefCell<Option<Goto>>,
        /// The cover that was pressed to open it.
        pub origin: glib::WeakRef<CoverView>,
        /// Something changed while it was not in front.
        pub stale: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Page {
        const NAME: &'static str = "SegnoPage";
        type Type = super::Page;
        type ParentType = adw::NavigationPage;
    }

    impl ObjectImpl for Page {}
    impl WidgetImpl for Page {}
    impl NavigationPageImpl for Page {}
}

glib::wrapper! {
    pub struct Page(ObjectSubclass<imp::Page>)
        @extends adw::NavigationPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Page {
    pub fn new(content: Rc<dyn Content>, title: &str, section: Option<Section>, shows: Option<Goto>) -> Self {
        let page: Self = glib::Object::builder().property("title", title).build();
        page.set_child(Some(&content.widget()));
        let imp = page.imp();
        imp.section.set(section);
        imp.shows.replace(shows);
        imp.stale.set(true);
        let _ = imp.content.set(content);
        page.follow_input();
        page
    }

    /// The keys and the mouse button for Back lead over like the button does. The navigation view would only cut, and it
    /// gets them before the window, which listens for them everywhere else.
    fn follow_input(&self) {
        fn back(page: &glib::WeakRef<Page>) -> bool {
            let shell = page.upgrade().and_then(|page| page.ancestor(Shell::static_type()));
            shell.and_downcast::<Shell>().is_some_and(|shell| shell.back())
        }
        let keys = gtk::EventControllerKey::new();
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, state| {
            let held = state & gtk::accelerator_get_default_mod_mask();
            let is_back = match key {
                gdk::Key::Escape | gdk::Key::Back => held.is_empty(),
                gdk::Key::Left | gdk::Key::KP_Left => held == gdk::ModifierType::ALT_MASK,
                _ => false,
            };
            (is_back && back(&weak)).into()
        });
        self.add_controller(keys);
        let click = gtk::GestureClick::builder().button(8).build();
        let weak = self.downgrade();
        click.connect_pressed(move |click, _, _, _| {
            if back(&weak) {
                click.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        self.add_controller(click);
    }

    pub fn section(&self) -> Option<Section> {
        self.imp().section.get()
    }

    pub fn shows(&self, page: &Goto) -> bool {
        self.imp().shows.borrow().as_ref() == Some(page)
    }

    pub fn set_stale(&self) {
        self.imp().stale.set(true);
    }

    /// Reads it if something may have changed. A read on its way is not ended for that, or news that keep coming would
    /// never let one arrive: another one follows it.
    pub fn refresh(&self) {
        let content = self.imp().content.get().filter(|content| !content.frame().is_reading());
        if let Some(content) = content.filter(|_| self.imp().stale.replace(false)) {
            content.clone().read();
        }
    }

    pub fn expect(&self, thing: &Thing, origin: &CoverView) {
        self.imp().origin.set(Some(origin));
        self.imp().content.get().inspect(|content| content.expect(thing));
    }

    pub fn origin(&self) -> Option<CoverView> {
        self.imp().origin.upgrade()
    }

    pub fn cover(&self) -> Option<CoverView> {
        self.imp().content.get()?.cover()
    }

    /// Whether there is more to see than that it waits.
    pub fn is_ready(&self) -> bool {
        let stack = self.child().and_downcast::<gtk::Stack>();
        stack.is_none_or(|stack| stack.visible_child_name().is_none_or(|name| name != "waiting"))
    }

    pub fn showing(&self) -> Showing {
        self.imp().content.get().map(|content| content.showing()).unwrap_or_default()
    }
}

/// So long nothing is shown before a spinner is.
const PATIENCE: Duration = Duration::from_millis(400);

/// So long after it failed the rest of a list is asked for again.
const REST_AGAIN: Duration = Duration::from_secs(5);

/// Holds a page's content and what stands there while there is none.
pub struct Frame {
    pub stack: gtk::Stack,
    error: adw::StatusPage,
    reading: RefCell<Option<glib::JoinHandle<()>>>,
    /// Only the beginning of a list is there.
    is_start: Cell<bool>,
    /// Its rest is asked for again soon.
    is_again: Cell<bool>,
}

impl Frame {
    pub fn new(content: &impl IsA<gtk::Widget>) -> Self {
        let stack = gtk::Stack::new();
        let waiting = gtk::Stack::new();
        waiting.add_named(&gtk::Box::default(), Some("nothing"));
        let spinner =
            adw::Spinner::builder().width_request(32).height_request(32).halign(gtk::Align::Center).build();
        waiting.add_named(&spinner, Some("spinner"));
        let shown = waiting.downgrade();
        glib::timeout_add_local_once(PATIENCE, move || {
            _ = shown.upgrade().map(|waiting| waiting.set_visible_child_name("spinner"));
        });
        let error = adw::StatusPage::builder().icon_name("dialog-warning-symbolic").build();
        stack.add_named(&waiting, Some("waiting"));
        stack.add_named(content, Some("content"));
        stack.add_named(&error, Some("other"));
        Self {
            stack,
            error,
            reading: RefCell::default(),
            is_start: Cell::default(),
            is_again: Cell::default(),
        }
    }

    pub fn show_content(&self) {
        self.stack.set_visible_child_name("content");
    }

    /// Instead of the content.
    pub fn say(&self, icon: &str, title: &str, words: &str) {
        self.error.set_icon_name(Some(icon));
        self.error.set_title(title);
        self.error.set_description(Some(words));
        self.stack.set_visible_child_name("other");
    }

    pub fn has_content(&self) -> bool {
        self.stack.visible_child_name().is_some_and(|name| name == "content")
    }

    fn is_reading(&self) -> bool {
        self.reading.borrow().is_some()
    }

    fn page(&self) -> Option<Page> {
        self.stack.ancestor(Page::static_type()).and_downcast()
    }

    fn is_in_view(&self) -> bool {
        let shell = self.stack.ancestor(Shell::static_type()).and_downcast::<Shell>();
        let in_view = shell.and_then(|shell| shell.visible_page());
        in_view.is_some() && in_view == self.page()
    }

    /// Reads what became old, if it is the page in view. Any other does when it is shown.
    fn refresh(&self) {
        _ = self.page().filter(|_| self.is_in_view()).inspect(Page::refresh);
    }

    /// What is on its way is not wanted any more.
    fn stop(&self) {
        _ = self.reading.take().map(|reading| reading.abort());
    }

    /// A newer read replaces one that is still on its way.
    fn start(&self, running: impl Future<Output = ()> + 'static) {
        // Before the new one begins, and never from within itself: `arrived` and `fail` come first.
        self.stop();
        self.reading.replace(Some(glib::spawn_future_local(running)));
    }

    /// All of it is shown.
    fn arrived(&self) {
        self.reading.take();
        self.is_start.set(false);
        self.refresh();
    }

    fn fail(&self, error: ReadError) {
        self.reading.take();
        // The next time it is shown it tries again.
        self.page().inspect(Page::set_stale);
        // A page that is there already stays usable without Segno.
        if !self.has_content() || error == ReadError::Gone {
            let (title, text) = words::read_error(error);
            self.say("dialog-warning-symbolic", title, text);
        }
    }
}

/// Reads and then shows. A newer read replaces one that is still on its way.
pub fn read<P: Content + 'static, T: 'static>(
    page: &Rc<P>,
    reading: impl Future<Output = Result<T, ReadError>> + 'static,
    then: impl FnOnce(&Rc<P>, T) + 'static,
) {
    let weak = Rc::downgrade(page);
    page.frame().start(async move {
        let answer = reading.await;
        let Some(page) = weak.upgrade() else { return };
        match answer {
            Ok(answer) => {
                page.frame().show_content();
                then(&page, answer);
                page.frame().arrived();
            }
            Err(error) => page.frame().fail(error),
        }
    });
}

/// The same for a long list. `start` is read first, for a page that shows nothing of it yet. `then` gets it with the
/// number of all, if that is known, and after it the whole list. `before` is waited for first.
pub fn read_list<P: Content + 'static, T: 'static>(
    page: &Rc<P>,
    before: impl Future<Output = ()> + 'static,
    start: Option<Reading<Start<T>>>,
    whole: impl FnOnce() -> Reading<Vec<Arc<T>>> + 'static,
    then: impl Fn(&Rc<P>, Vec<Arc<T>>, Option<usize>) + 'static,
) {
    let weak = Rc::downgrade(page);
    page.frame().start(async move {
        before.await;
        if let Some(start) = start {
            let start = start.await;
            let Some(page) = weak.upgrade() else { return };
            match start {
                Ok(Start { items, total }) => {
                    page.frame().is_start.set(true);
                    page.frame().show_content();
                    then(&page, items, total);
                }
                Err(error) => return fail_list(&page, error),
            }
        }
        let answer = whole().await;
        let Some(page) = weak.upgrade() else { return };
        match answer {
            Ok(items) => {
                let count = items.len();
                page.frame().show_content();
                then(&page, items, Some(count));
                page.frame().arrived();
            }
            Err(error) => fail_list(&page, error),
        }
    });
}

fn fail_list<P: Content + 'static>(page: &Rc<P>, error: ReadError) {
    page.frame().fail(error);
    // Nobody would see that the rest is missing.
    if page.frame().is_start.get() && !page.frame().is_again.replace(true) {
        let weak = Rc::downgrade(page);
        glib::timeout_add_local_once(REST_AGAIN, move || {
            let Some(page) = weak.upgrade() else { return };
            page.frame().is_again.set(false);
            page.frame().refresh();
        });
    }
}
