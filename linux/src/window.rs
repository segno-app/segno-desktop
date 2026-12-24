//! The window: the album colour behind everything, and in front of it the stage the app is in.

use std::{cell::RefCell, rc::Rc};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{CompositeTemplate, TemplateChild, gdk, gio, glib};

use crate::{
    app::App,
    context::{Context, Goto},
    pages::sign_in::SignIn,
    settings::Settings,
    shell::Shell,
    theme::Backdrop,
};

mod imp {
    use super::*;

    #[derive(Default, CompositeTemplate)]
    #[template(file = "ui/window.blp")]
    pub struct Window {
        #[template_child]
        pub backdrop: TemplateChild<Backdrop>,
        #[template_child]
        pub toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub stages: TemplateChild<gtk::Stack>,
        #[template_child]
        pub unreachable: TemplateChild<adw::StatusPage>,
        pub shell: RefCell<Option<Shell>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "SegnoWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(class: &mut Self::Class) {
            Backdrop::ensure_type();
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for Window {}
    impl WidgetImpl for Window {
        fn realize(&self) {
            self.parent_realize();
            let Some(surface) = self.obj().surface() else { return };
            let window = self.obj().downgrade();
            surface.connect_scale_notify(move |_| {
                window.upgrade().inspect(|window| draw_again(window.upcast_ref()));
            });
        }
    }

    /// GTK keeps what was drawn when only the scale changes, and covers are drawn for the pixels of the screen.
    fn draw_again(widget: &gtk::Widget) {
        widget.queue_draw();
        let mut child = widget.first_child();
        while let Some(widget) = child {
            draw_again(&widget);
            child = widget.next_sibling();
        }
    }

    impl WindowImpl for Window {}
    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget,
            gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    pub fn new(app: &Rc<App>, settings: &Settings) -> Self {
        let window: Self = glib::Object::builder()
            .property("application", &app.application)
            .property("title", crate::names::APP_NAME)
            .build();
        window.add_css_class("segno");
        let values = settings.get();
        window.set_default_size(values.width, values.height);
        window.set_maximized(values.maximized);
        let weak = window.downgrade();
        window.imp().stages.connect_visible_child_name_notify(move |_| {
            _ = weak.upgrade().map(|window| window.ground());
        });
        window.follow_back();
        window
    }

    /// Esc, the Back key and the mouse's button for it. What is open takes them first, and so does the page. The window gets
    /// them also when nothing has the focus, as after Now Playing has come.
    fn follow_back(&self) {
        let keys = gtk::EventControllerKey::new();
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, state| {
            let is_plain = (state & gtk::accelerator_get_default_mod_mask()).is_empty();
            let shell = weak.upgrade().and_then(|window| window.free_shell()).filter(|_| is_plain);
            let is_done = shell.is_some_and(|shell| match key {
                // In a queue beside the page, Esc is only for the queue.
                gdk::Key::Escape => !shell.is_in_queue() && shell.back(),
                gdk::Key::Back => shell.back(),
                _ => false,
            });
            is_done.into()
        });
        self.add_controller(keys);
        let click = gtk::GestureClick::builder().button(8).build();
        let weak = self.downgrade();
        click.connect_pressed(move |click, _, _, _| {
            let shell = weak.upgrade().and_then(|window| window.free_shell());
            if shell.is_some_and(|shell| shell.back()) {
                click.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        self.add_controller(click);
    }

    /// Only while it can be seen, with no dialog and no menu open.
    pub fn free_shell(&self) -> Option<Shell> {
        let is_free = |shell: &Shell| shell.is_mapped() && !self.has_dialog_or_menu();
        self.shell().filter(is_free)
    }

    pub fn has_dialog_or_menu(&self) -> bool {
        fn has_popover(widget: &gtk::Widget) -> bool {
            let children = std::iter::successors(widget.first_child(), gtk::Widget::next_sibling);
            let mut shown = children.filter(gtk::Widget::is_mapped);
            shown.any(|child| child.is::<gtk::Popover>() || has_popover(&child))
        }
        self.visible_dialog().is_some() || has_popover(self.upcast_ref())
    }

    /// For the next start (REQ-DSK-07).
    pub fn remember(&self, settings: &Settings) {
        settings.change(|values| {
            (values.width, values.height) = self.default_size();
            values.maximized = self.is_maximized();
            if let Some(shell) = &*self.imp().shell.borrow() {
                shell.remember(values);
            }
        });
    }

    pub fn backdrop(&self) -> &Backdrop {
        &self.imp().backdrop
    }

    /// The backdrop is black at the bottom only where the player bar stands.
    pub fn ground(&self) {
        let imp = self.imp();
        let is_library = imp.stages.visible_child_name().is_some_and(|name| name == "library");
        let covered = imp.shell.borrow().as_ref().is_some_and(Shell::shows_now_playing);
        imp.backdrop.set_floor(is_library && !covered);
    }

    /// Fades to a page that is not part of the window's own.
    fn put(&self, name: &str, child: &impl IsA<gtk::Widget>) {
        let stages = &self.imp().stages;
        if let Some(before) = stages.child_by_name(name) {
            stages.remove(&before);
        }
        stages.add_named(child, Some(name));
        stages.set_visible_child_name(name);
    }

    pub fn wait(&self) {
        self.imp().stages.set_visible_child_name("waiting");
    }

    pub fn show_sign_in(&self, page: &impl IsA<gtk::Widget>) {
        self.imp().shell.take();
        self.remove_css_class("with-player");
        self.put("sign-in", page);
        if let Some(library) = self.imp().stages.child_by_name("library") {
            self.imp().stages.remove(&library);
        }
    }

    pub fn sign_in_page(&self) -> Option<SignIn> {
        self.imp().stages.child_by_name("sign-in").and_downcast()
    }

    pub fn show_unreachable(&self, words: &str) {
        self.imp().unreachable.set_description(Some(words));
        self.imp().stages.set_visible_child_name("unreachable");
    }

    /// Everything a signed-in user sees. It is made once for each sign-in.
    pub fn show_library(&self, context: &Rc<Context>) {
        if self.imp().shell.borrow().is_some() {
            return self.imp().stages.set_visible_child_name("library");
        }
        tracing::debug!("shell");
        let shell = Shell::new(context);
        self.add_css_class("with-player");
        self.put("library", &shell);
        self.imp().shell.replace(Some(shell));
    }

    pub fn shell(&self) -> Option<Shell> {
        self.imp().shell.borrow().clone()
    }

    pub fn open(&self, page: &Goto) {
        self.shell().inspect(|shell| shell.open(page));
    }

    /// One line at the bottom.
    pub fn say(&self, text: &str) {
        let toast = adw::Toast::new(text);
        toast.set_use_markup(false);
        self.toast(toast);
    }

    pub fn toast(&self, toast: adw::Toast) {
        self.imp().toasts.add_toast(toast);
    }
}
