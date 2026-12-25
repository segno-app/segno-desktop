//! Title bar, sections and pages, with the queue at the side and the player below.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{CompositeTemplate, TemplateChild, gdk, glib};
use segno_client::machine::link::Connection;

use crate::{
    context::{Context, Goto},
    pages::{
        Page, Section, album::Album, albums::Albums, artist::Artist, artists::Artists, home::Home,
        playlist::Playlist, search::Search,
    },
    player::{
        bar::{Bar, Room},
        now_playing::NowPlaying,
        popovers::DjButton,
    },
    queue::{self, QueueColumn},
    settings::Values,
    state::{About, State},
    thing::Thing,
    widgets::{
        cover::CoverView,
        moving::{Kind, Moving, Travel},
        tile::{Spot, Tile},
    },
    window::Window,
    words,
};

mod imp {
    use super::*;

    #[derive(Default, CompositeTemplate)]
    #[template(file = "ui/shell.blp")]
    pub struct Shell {
        /// Had the focus when a breakpoint changed.
        pub kept: glib::WeakRef<gtk::Widget>,
        /// The same, if it is a tile, until it has the focus again.
        pub kept_tile: RefCell<Option<Rc<Spot>>>,
        /// Counts the changes, so that an older one ends nothing of a newer one.
        pub changes: Cell<u32>,
        #[template_child]
        pub queue_button: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub queues_place: TemplateChild<adw::Bin>,
        #[template_child]
        pub dj_place: TemplateChild<adw::Bin>,
        pub dj: OnceCell<DjButton>,
        #[template_child]
        pub wide: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub covered: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub tight: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub small: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub tiny: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub views: TemplateChild<gtk::Stack>,
        #[template_child]
        pub split: TemplateChild<adw::OverlaySplitView>,
        #[template_child]
        pub back: TemplateChild<gtk::Button>,
        #[template_child]
        pub search_button: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub search_entry: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub title: TemplateChild<gtk::Stack>,
        #[template_child]
        pub switcher: TemplateChild<adw::ViewSwitcher>,
        #[template_child]
        pub switcher_bar: TemplateChild<adw::ViewSwitcherBar>,
        #[template_child]
        pub banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub page_view: TemplateChild<adw::ToolbarView>,
        #[template_child]
        pub pages: TemplateChild<adw::NavigationView>,
        /// The window got another size, and the queue comes or goes with that.
        pub is_fitting: Cell<bool>,
        /// Between the pages, and between them and Now Playing.
        pub turning: OnceCell<Moving>,
        pub rising: OnceCell<Moving>,
        #[template_child]
        pub queue_place: TemplateChild<adw::Bin>,
        #[template_child]
        pub player_place: TemplateChild<adw::Bin>,
        /// Only for the switchers: its children are empty.
        #[template_child]
        pub sections: TemplateChild<adw::ViewStack>,
        pub context: OnceCell<Rc<Context>>,
        pub search: OnceCell<(Page, Rc<Search>)>,
        /// What was in the field when another page came. Only from an empty field does typing start a search.
        pub searched: RefCell<glib::GString>,
        /// They stay, so a section is found as it was left.
        pub roots: RefCell<HashMap<Section, Page>>,
        /// While the marked section follows the page and not the other way round.
        pub following: Cell<bool>,
        pub room: Cell<Room>,
        /// The queue lies over the page.
        pub is_covered: Cell<bool>,
        /// Whether the queue stands beside the page once there is room for it (REQ-QUE-01).
        pub wants_queue: Cell<bool>,
        pub bar: OnceCell<Rc<Bar>>,
        pub queue: OnceCell<Rc<QueueColumn>>,
        pub now_playing: OnceCell<Rc<NowPlaying>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Shell {
        const NAME: &'static str = "SegnoShell";
        type Type = super::Shell;
        type ParentType = adw::BreakpointBin;

        fn class_init(class: &mut Self::Class) {
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for Shell {}
    impl WidgetImpl for Shell {}
    impl BreakpointBinImpl for Shell {}
}

glib::wrapper! {
    pub struct Shell(ObjectSubclass<imp::Shell>)
        @extends adw::BreakpointBin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Shell {
    pub fn new(context: &Rc<Context>) -> Self {
        let shell: Self = glib::Object::new();
        let imp = shell.imp();
        let _ = imp.context.set(context.clone());
        for section in Section::ALL {
            let name = section.name();
            imp.sections.add_titled_with_icon(&adw::Bin::new(), Some(name), name, section.icon());
        }
        let search = Search::new(context);
        let _ = imp.search.set((Page::new(search.clone(), "Search", None, None), search));

        let (bar, column, now_playing) =
            (Bar::new(context), QueueColumn::new(context), NowPlaying::new(context));
        let dj = DjButton::new(context);
        imp.dj_place.set_child(Some(&dj.widget));
        imp.queues_place.set_child(Some(&queue::queues_button(context)));
        let _ = imp.dj.set(dj);
        imp.split
            .bind_property("show-sidebar", &column.toggle, "active")
            .sync_create()
            .bidirectional()
            .build();
        // The focus goes along. After a click, because the split view moves it itself before it says so.
        let (page, own) = (imp.queue_button.downgrade(), column.toggle.downgrade());
        column.toggle.connect_clicked(move |_| _ = page.upgrade().map(|twin| twin.grab_focus()));
        imp.queue_button.connect_clicked(move |_| _ = own.upgrade().map(|twin| twin.grab_focus()));
        imp.player_place.set_child(Some(&bar.widget));
        imp.queue_place.set_child(Some(&column.widget));
        imp.views.add_named(&now_playing.widget, Some("now-playing"));
        let _ = imp.bar.set(bar);
        let _ = imp.queue.set(column);
        let _ = imp.now_playing.set(now_playing);

        imp.page_view.set_content(gtk::Widget::NONE);
        let turning = Moving::new(&*imp.pages);
        imp.page_view.set_content(Some(&turning));
        shell.set_child(gtk::Widget::NONE);
        let rising = Moving::new(&*imp.views);
        shell.set_child(Some(&rising));
        let weak = shell.downgrade();
        rising.connect_map(move |_| {
            let weak = weak.clone();
            // The window has looked for one by then, and the lists have their tiles.
            glib::idle_add_local_full(glib::Priority::LOW, move || {
                _ = weak.upgrade().map(|shell| shell.give_focus_back());
                glib::ControlFlow::Break
            });
        });
        let _ = (imp.turning.set(turning), imp.rising.set(rising));

        shell.show_buttons();
        shell.follow_sections();
        shell.follow_pages();
        shell.follow_search();
        shell.connect_current_breakpoint_notify(Self::fit);
        shell.show_banner(&context.state);
        context.state.on(About::Connection, &shell, Self::show_banner);
        // Without a song there is nothing for Now Playing to show.
        context.state.on(About::Live, &shell, |shell, state| {
            if state.now().is_none() {
                shell.close_now_playing();
            }
        });

        // "Today" is another day after midnight. After sleep the clock is looked at again too.
        let (weak, day) = (shell.downgrade(), Cell::new(words::today()));
        glib::timeout_add_seconds_local(30, move || {
            let Some(shell) = weak.upgrade() else { return glib::ControlFlow::Break };
            if day.replace(words::today()) != words::today() {
                shell.read_again();
            }
            glib::ControlFlow::Continue
        });

        imp.split.set_show_sidebar(context.settings.get().queue_shown);
        shell.go(Section::default());
        shell
    }

    /// Another breakpoint applies.
    fn fit(&self) {
        self.keep_focus();
        let imp = self.imp();
        let now = self.current_breakpoint();
        let is = |breakpoint: &adw::Breakpoint| now.as_ref() == Some(breakpoint);
        let room = match () {
            () if now.is_none() => Room::Full,
            () if is(&imp.wide) => Room::Wide,
            () if is(&imp.small) || is(&imp.tiny) => Room::Small,
            () if is(&imp.tight) => Room::Tight,
            () => Room::Medium,
        };
        let is_covered = room <= Room::Tight || is(&imp.covered);
        if imp.is_covered.replace(is_covered) != is_covered {
            if is_covered {
                imp.wants_queue.set(imp.split.shows_sidebar());
            }
            imp.is_fitting.set(true);
            imp.split.set_show_sidebar(!is_covered && imp.wants_queue.get());
            imp.is_fitting.set(false);
        }
        imp.room.set(room);
        imp.bar.get().inspect(|bar| bar.set_room(room));
        imp.now_playing.get().inspect(|now_playing| now_playing.set_room(room));
        imp.dj.get().inspect(|dj| dj.set_named(room > Room::Tight));
        self.show_buttons();
        self.show_title();
    }

    /// The lost connection, or else that the versions do not fit. The words stay while it goes.
    fn show_banner(&self, state: &State) {
        let banner = &self.imp().banner;
        let is_lost = state.connection() == Some(Connection::Reconnecting);
        let words = if is_lost { Some(words::CONNECTION_LOST) } else { words::versions(state.versions()) };
        if let Some(words) = words {
            banner.set_title(words);
            banner.set_button_label(is_lost.then_some("Try Again"));
        }
        banner.set_revealed(words.is_some());
    }

    /// While the queue's column is open, its own title bar has these three.
    fn show_buttons(&self) {
        let imp = self.imp();
        let is_closed = !imp.split.shows_sidebar();
        imp.dj_place.set_visible(is_closed);
        imp.queues_place.set_visible(is_closed && imp.room.get() > Room::Small);
        imp.queue_button.set_visible(is_closed);
    }

    pub fn remember(&self, values: &mut Values) {
        let imp = self.imp();
        values.queue_shown =
            if imp.is_covered.get() { imp.wants_queue.get() } else { imp.split.shows_sidebar() };
    }

    #[expect(clippy::expect_used, reason = "set in new, before anything else can call this")]
    fn context(&self) -> &Rc<Context> {
        self.imp().context.get().expect("set in new")
    }

    pub fn visible_page(&self) -> Option<Page> {
        self.imp().pages.visible_page().and_downcast()
    }

    // Sections.

    fn follow_sections(&self) {
        let imp = self.imp();
        let weak = self.downgrade();
        imp.sections.connect_visible_child_name_notify(move |_| {
            let Some(shell) = weak.upgrade() else { return };
            if !shell.imp().following.get() {
                shell.go(shell.marked());
            }
        });
        // A click on the marked section says nothing to the switcher, but goes back to the section's own page.
        for switcher in [imp.switcher.upcast_ref::<gtk::Widget>(), imp.switcher_bar.upcast_ref()] {
            let click = gtk::GestureClick::new();
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            let weak = self.downgrade();
            click.connect_released(move |_, _, _, _| {
                let weak = weak.clone();
                glib::idle_add_local_once(move || _ = weak.upgrade().map(|shell| shell.go(shell.marked())));
            });
            switcher.add_controller(click);
        }
    }

    fn marked(&self) -> Section {
        let name = self.imp().sections.visible_child_name();
        name.and_then(|name| Section::from_name(&name)).unwrap_or_default()
    }

    /// To the page of a section, as it was left.
    pub fn go(&self, section: Section) {
        let context = self.context();
        let root = self.imp().roots.borrow().get(&section).cloned();
        let root = root.unwrap_or_else(|| {
            let content: Rc<dyn crate::pages::Content> = match section {
                Section::Home => Home::new(context),
                Section::Artists => Artists::new(context),
                Section::Albums => Albums::new(context),
            };
            let page = Page::new(content, section.name(), Some(section), None);
            self.imp().roots.borrow_mut().insert(section, page.clone());
            page
        });
        if self.visible_page().as_ref() != Some(&root) {
            self.turn(None, |pages| pages.replace(&[root.upcast()]));
        }
    }

    /// Leads over to another page. A cover that both show travels.
    fn turn(&self, travel: Option<Travel>, change: impl FnOnce(&adw::NavigationView)) {
        let imp = self.imp();
        let Some(turning) = imp.turning.get().filter(|_| !self.shows_now_playing()) else {
            return change(&imp.pages);
        };
        let weak = self.downgrade();
        let is_ready =
            move || weak.upgrade().and_then(|shell| shell.visible_page()).is_none_or(|page| page.is_ready());
        turning.change(Kind::Page, travel, is_ready, || change(&imp.pages));
    }

    // Pages.

    fn follow_pages(&self) {
        let imp = self.imp();
        let weak = self.downgrade();
        imp.pages.connect_visible_page_notify(move |_| _ = weak.upgrade().map(|shell| shell.page_changed()));
        let weak = self.downgrade();
        imp.back.connect_clicked(move |_| _ = weak.upgrade().map(|shell| shell.back()));
        let weak = self.downgrade();
        imp.split.connect_show_sidebar_notify(move |_| _ = weak.upgrade().map(|shell| shell.queue_moves()));
    }

    /// Beside the page the queue takes room from it, over it nothing changes.
    fn queue_moves(&self) {
        self.show_buttons();
        let imp = self.imp();
        if imp.is_fitting.get() || imp.split.is_collapsed() {
            return;
        }
        let Some(turning) = imp.turning.get() else { return };
        let wide = adw::LengthUnit::Sp.to_px(imp.split.max_sidebar_width(), Some(&self.settings()));
        let wide = imp.queue_place.measure(gtk::Orientation::Horizontal, -1).0.max(wide as i32);
        // What the split view has in all does not change.
        turning.widen(imp.split.width() - if imp.split.shows_sidebar() { wide } else { 0 });
    }

    /// Back first closes what lies over the page: Now Playing, or the queue. `false` when there is nothing to go back from.
    pub fn back(&self) -> bool {
        let imp = self.imp();
        if self.shows_now_playing() {
            self.close_now_playing();
            return true;
        }
        if imp.split.is_collapsed() && imp.split.shows_sidebar() {
            let had_focus = self.is_in_queue();
            imp.split.set_show_sidebar(false);
            if had_focus {
                imp.queue_button.grab_focus();
            }
            return true;
        }
        self.leave_page()
    }

    /// Whether the keyboard is in the queue's column.
    pub fn is_in_queue(&self) -> bool {
        let focus = self.root().and_then(|root| root.focus());
        focus.is_some_and(|focus| focus.is_ancestor(&*self.imp().queue_place))
    }

    fn leave_page(&self) -> bool {
        let can = self.visible_page().is_some_and(|page| self.imp().pages.previous_page(&page).is_some());
        if !can {
            return false;
        }
        let travel = self.visible_page().and_then(|page| {
            let origin = page.origin()?.downgrade();
            Some(Travel { from: page.cover()?, to: Box::new(move || origin.upgrade()) })
        });
        self.turn(travel, |pages| _ = pages.pop());
        true
    }

    fn page_changed(&self) {
        let Some(page) = self.visible_page() else { return };
        let imp = self.imp();
        if let Some(section) = page.section() {
            imp.following.set(true);
            imp.sections.set_visible_child_name(section.name());
            imp.following.set(false);
        }
        imp.back.set_visible(imp.pages.previous_page(&page).is_some());
        let searching = self.is_searching();
        imp.search_button.set_active(searching);
        let (entry, text) = (&imp.search_entry, imp.search_entry.text());
        if searching {
            if text.is_empty() {
                let before = imp.searched.borrow().clone();
                entry.set_text(&before);
                entry.set_position(-1);
            }
            // Only now: `focus_search` tells by it that a text comes back.
            imp.searched.take();
        } else if !text.is_empty() {
            imp.searched.replace(text);
            entry.set_text("");
        }
        self.show_title();
        page.refresh();
        self.colour_changed();
    }

    pub fn open(&self, goto: &Goto) {
        self.open_page(goto, None);
    }

    pub fn open_from(&self, thing: &Thing, origin: &CoverView) {
        thing.page().inspect(|page| self.open_page(page, Some((thing, origin))));
    }

    fn open_page(&self, goto: &Goto, from: Option<(&Thing, &CoverView)>) {
        // One movement is enough.
        let is_covered = self.shows_now_playing();
        self.close_now_playing();
        if self.visible_page().is_some_and(|page| page.shows(goto)) {
            return;
        }
        let context = self.context();
        let shows = Some(goto.clone());
        let page = match goto {
            Goto::Album(id) => Page::new(Album::new(context, id), "Album", Some(Section::Albums), shows),
            Goto::Artist(id) => Page::new(Artist::new(context, id), "Artist", Some(Section::Artists), shows),
            Goto::Playlist(id) => Page::new(Playlist::new(context, id), "Playlist", None, shows),
        };
        let travel = from.map(|(thing, origin)| {
            page.expect(thing, origin);
            let page = page.downgrade();
            Travel { from: origin.clone(), to: Box::new(move || page.upgrade()?.cover()) }
        });
        if is_covered {
            self.imp().pages.push(&page);
        } else {
            self.turn(travel, |pages| pages.push(&page));
        }
        if self.imp().is_covered.get() {
            self.imp().split.set_show_sidebar(false);
        }
    }

    /// It is gone from the library.
    pub fn leave(&self, gone: &Goto) {
        if self.visible_page().is_some_and(|page| page.shows(gone)) {
            self.leave_page();
        }
        // Nor does Back lead there.
        let (pages, visible) = (&self.imp().pages, self.visible_page());
        let stack = pages.navigation_stack();
        let all = || (0..stack.n_items()).filter_map(|at| stack.item(at).and_downcast::<Page>());
        let stays = |page: &Page| Some(page) == visible.as_ref() || !page.shows(gone);
        let kept: Vec<adw::NavigationPage> = all().filter(stays).map(Cast::upcast).collect();
        if kept.len() < all().count() {
            pages.replace(&kept);
        }
        self.read_again();
    }

    /// Something in the library changed (REQ-BRW-10).
    pub fn read_again(&self) {
        let stack = self.imp().pages.navigation_stack();
        let stacked = (0..stack.n_items()).filter_map(|at| stack.item(at).and_downcast::<Page>());
        let all: Vec<_> = stacked.chain(self.imp().roots.borrow().values().cloned()).collect();
        for page in all {
            page.set_stale();
        }
        self.visible_page().inspect(Page::refresh);
        self.imp().now_playing.get().inspect(|now_playing| now_playing.read_again());
    }

    pub fn colour_changed(&self) {
        let page = self.visible_page().filter(|_| !self.shows_now_playing());
        let showing = page.map(|page| page.showing()).unwrap_or_default();
        self.context().client.showing(showing);
    }

    // Now Playing.

    pub fn shows_now_playing(&self) -> bool {
        self.imp().views.visible_child_name().is_some_and(|name| name == "now-playing")
    }

    pub fn show_now_playing(&self, open: bool) {
        let open = open && self.context().state.now().is_some();
        if open == self.shows_now_playing() {
            return;
        }
        let imp = self.imp();
        let (Some(bar), Some(now_playing), Some(rising)) =
            (imp.bar.get(), imp.now_playing.get(), imp.rising.get())
        else {
            return;
        };
        // First, so that it comes in with its content.
        now_playing.set_open(open);
        let (small, large) = (bar.cover.clone(), now_playing.cover.clone());
        let (from, to) = if open { (small, large) } else { (large, small) };
        let travel = Travel { from, to: Box::new(move || Some(to.clone())) };
        rising.change(
            Kind::Page,
            Some(travel),
            || true,
            || {
                imp.views.set_visible_child_name(if open { "now-playing" } else { "library" });
            },
        );
        _ = self.root().and_downcast::<Window>().map(|window| window.ground());
        self.colour_changed();
    }

    pub fn close_now_playing(&self) {
        self.show_now_playing(false);
    }

    pub fn toggle_queue(&self) {
        let imp = self.imp();
        let Some(queue) = imp.queue.get() else { return };
        if self.shows_now_playing() {
            // Nobody saw there whether it is open.
            self.close_now_playing();
            imp.split.set_show_sidebar(true);
            queue.toggle.grab_focus();
            return;
        }
        let (page, own) = (imp.queue_button.upcast_ref::<gtk::Widget>(), queue.toggle.upcast_ref());
        let is_open = imp.split.shows_sidebar();
        let (leaves, comes): (&gtk::Widget, &gtk::Widget) = if is_open { (own, page) } else { (page, own) };
        let has_focus = leaves.has_focus();
        imp.split.set_show_sidebar(!is_open);
        if has_focus {
            comes.grab_focus();
        }
    }

    pub fn show_current(&self) {
        self.close_now_playing();
        self.imp().split.set_show_sidebar(true);
        self.imp().queue.get().inspect(|queue| queue.list.show_current());
    }

    // Search.

    fn follow_search(&self) {
        let imp = self.imp();
        let entry = &imp.search_entry;
        self.connect_map(Self::take_keys);
        self.connect_unmap(Self::take_keys);
        self.connect_root_notify(|shell| {
            let Some(window) = shell.root().and_downcast::<adw::ApplicationWindow>() else { return };
            let weak = shell.downgrade();
            window.connect_visible_dialog_notify(move |_| _ = weak.upgrade().map(|shell| shell.take_keys()));
        });
        let weak = self.downgrade();
        entry.connect_changed(move |_| _ = weak.upgrade().map(|shell| shell.focus_search()));
        let weak = self.downgrade();
        entry.connect_search_started(move |_| _ = weak.upgrade().map(|shell| shell.start_search()));
        let weak = self.downgrade();
        entry.connect_search_changed(move |entry| {
            let Some(shell) = weak.upgrade() else { return };
            if let (true, Some((_, search))) = (shell.is_searching(), shell.imp().search.get()) {
                search.search(&entry.text());
            }
        });
        let weak = self.downgrade();
        entry.connect_activate(move |entry| {
            let Some(shell) = weak.upgrade() else { return };
            let Some((_, search)) = shell.imp().search.get() else { return };
            search.search(&entry.text());
            search.open_best();
        });
        let weak = self.downgrade();
        entry.connect_stop_search(move |_| _ = weak.upgrade().map(|shell| shell.stop_search()));
        let weak = self.downgrade();
        imp.search_button.connect_clicked(move |button| {
            let Some(shell) = weak.upgrade() else { return };
            if button.is_active() { shell.search() } else { shell.stop_search() }
        });
        // From the field down into the results.
        let keys = gtk::EventControllerKey::new();
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| match weak.upgrade() {
            Some(shell) if key == gdk::Key::Down => {
                shell.imp().pages.child_focus(gtk::DirectionType::TabForward);
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        });
        entry.add_controller(keys);
    }

    /// Typing anywhere starts a search. The window gets the keys also when nothing has the focus, but those in a dialog
    /// and in front of a hidden library are not for the search.
    fn take_keys(&self) {
        let window = self.root().and_downcast::<adw::ApplicationWindow>();
        let window = window.filter(|window| self.is_mapped() && window.visible_dialog().is_none());
        self.imp().search_entry.set_key_capture_widget(window.as_ref());
    }

    /// What is typed while a result has the focus goes on in the field, or a space would open the result.
    fn focus_search(&self) {
        let imp = self.imp();
        // Another text than the one that comes back with the page.
        if self.is_searching() && imp.searched.borrow().is_empty() && !self.is_typing() {
            imp.search_entry.grab_focus();
            imp.search_entry.set_position(-1);
        }
    }

    fn is_typing(&self) -> bool {
        let entry = &self.imp().search_entry;
        entry.has_focus() || entry.focus_child().is_some()
    }

    fn is_searching(&self) -> bool {
        let search = self.imp().search.get().map(|(page, _)| page.clone());
        search.is_some() && self.visible_page() == search
    }

    pub fn start_search(&self) {
        self.close_now_playing();
        let imp = self.imp();
        let Some((page, search)) = imp.search.get() else { return };
        if !self.is_searching() {
            let stack = imp.pages.navigation_stack();
            let is_open = (0..stack.n_items()).any(|at| stack.item(at).as_ref() == Some(page.upcast_ref()));
            if is_open {
                self.turn(None, |pages| _ = pages.pop_to_page(page));
            } else {
                self.turn(None, |pages| pages.push(page));
            }
        }
        self.show_title();
        search.search(&imp.search_entry.text());
        if !self.is_typing() {
            imp.search_entry.grab_focus();
        }
        // The focus selects the letter which began the search, and the next one would take its place.
        imp.search_entry.set_position(-1);
    }

    /// With the last search in the field, which goes with the first letter typed.
    pub fn search(&self) {
        self.start_search();
        self.imp().search_entry.select_region(0, -1);
    }

    pub fn search_for(&self, text: &str) {
        self.imp().search_entry.set_text(text);
        self.start_search();
    }

    fn stop_search(&self) {
        if self.is_searching() {
            self.turn(None, |pages| _ = pages.pop());
        }
        self.imp().search_entry.set_text("");
        self.imp().searched.take();
        self.imp().search_button.set_active(false);
    }

    fn show_title(&self) {
        let shown = match () {
            () if self.is_searching() => "search",
            () if self.imp().room.get() == Room::Small => "name",
            () => "sections",
        };
        // Only the field takes the room there is.
        self.imp().title.set_hexpand(shown == "search");
        // In the smallest window there is not enough room for both.
        self.imp().search_button.set_visible(shown != "search" || self.imp().room.get() != Room::Small);
        self.imp().title.set_visible_child_name(shown);
    }

    /// While a breakpoint changes nothing is shown, and the window looks for another focus. What had it gets it back.
    fn keep_focus(&self) {
        let imp = self.imp();
        // The very first layout hides nothing.
        if imp.rising.get().is_none_or(|rising| rising.is_child_visible()) {
            return;
        }
        imp.changes.set(imp.changes.get().wrapping_add(1));
        let focus = self.root().and_then(|root| root.focus()).filter(|focus| focus.is_ancestor(self));
        // The first of two changes in a row is the one that saw it.
        let is_first = imp.kept.upgrade().is_none() && imp.kept_tile.borrow().is_none();
        if let Some(focus) = focus.filter(|_| is_first) {
            imp.kept.set(Some(&focus));
            imp.kept_tile.replace(focus.downcast::<Tile>().ok().and_then(|tile| tile.spot()).map(Rc::new));
        }
    }

    fn give_focus_back(&self) {
        let imp = self.imp();
        // Another change has hidden it again, and shows it again soon.
        if !imp.rising.get().is_some_and(WidgetExt::is_mapped) {
            return;
        }
        let kept = imp.kept.upgrade();
        imp.kept.set(gtk::Widget::NONE);
        // Its tile can be gone by now.
        let spot = imp.kept_tile.borrow().clone();
        if let Some(spot) = spot {
            let (weak, change) = (self.downgrade(), imp.changes.get());
            return spot.focus_soon(imp.pages.upcast_ref(), move || {
                let shell = weak.upgrade().filter(|shell| shell.imp().changes.get() == change);
                _ = shell.map(|shell| shell.imp().kept_tile.take());
            });
        }
        let Some(kept) = kept else { return };
        let switchers = [imp.switcher.upcast_ref::<gtk::Widget>(), imp.switcher_bar.upcast_ref()];
        if kept.is_mapped() {
            match kept.downcast_ref::<gtk::Text>() {
                Some(text) => _ = text.grab_focus_without_selecting(),
                None => _ = kept.grab_focus(),
            }
        } else if switchers.iter().any(|switcher| kept.is_ancestor(*switcher)) {
            // The other one took its place.
            let shown = switchers.into_iter().find(|switcher| switcher.is_mapped());
            shown.and_then(chosen).inspect(|button| _ = button.grab_focus());
        } else if kept.is_ancestor(&*imp.queue_place) {
            imp.queue_button.grab_focus();
        } else {
            imp.pages.child_focus(gtk::DirectionType::TabForward);
        }
    }
}

/// The button of the section that is shown.
fn chosen(switcher: &gtk::Widget) -> Option<gtk::ToggleButton> {
    let button = switcher.downcast_ref::<gtk::ToggleButton>().filter(|button| button.is_active());
    button.cloned().or_else(|| {
        std::iter::successors(switcher.first_child(), WidgetExt::next_sibling)
            .find_map(|child| chosen(&child))
    })
}
