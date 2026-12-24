//! The sign-in page (REQ-SES-01).

use std::cell::OnceCell;

use adw::{prelude::*, subclass::prelude::*};
use gtk::{CompositeTemplate, TemplateChild, glib};

/// Address, user name and password.
type Submit = Box<dyn Fn(&str, &str, &str)>;

/// What is wrong, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Address,
    Password,
    None,
}

mod imp {
    use super::*;

    #[derive(Default, CompositeTemplate)]
    #[template(file = "ui/sign-in.blp")]
    pub struct SignIn {
        #[template_child]
        pub address: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub user: TemplateChild<adw::EntryRow>,
        #[template_child]
        pub password: TemplateChild<adw::PasswordEntryRow>,
        #[template_child]
        pub error: TemplateChild<gtk::Label>,
        #[template_child]
        pub sign_in: TemplateChild<gtk::Button>,
        #[template_child]
        pub busy: TemplateChild<gtk::Stack>,
        #[template_child]
        pub spinner: TemplateChild<adw::Spinner>,
        pub submit: OnceCell<Submit>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SignIn {
        const NAME: &'static str = "SegnoSignIn";
        type Type = super::SignIn;
        type ParentType = adw::Bin;

        fn class_init(class: &mut Self::Class) {
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for SignIn {}
    impl WidgetImpl for SignIn {}
    impl BinImpl for SignIn {}
}

glib::wrapper! {
    pub struct SignIn(ObjectSubclass<imp::SignIn>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SignIn {
    pub fn new(address: &str, user: &str, submit: impl Fn(&str, &str, &str) + 'static) -> Self {
        let page: Self = glib::Object::new();
        let imp = page.imp();
        let _ = imp.submit.set(Box::new(submit));
        imp.address.set_text(address);
        imp.user.set_text(user);
        for row in
            [imp.address.upcast_ref::<gtk::Editable>(), imp.user.upcast_ref(), imp.password.upcast_ref()]
        {
            let weak = page.downgrade();
            row.connect_changed(move |row| {
                row.remove_css_class("error");
                _ = weak.upgrade().map(|page| page.check());
            });
        }
        let weak = page.downgrade();
        imp.sign_in.connect_clicked(move |_| {
            let Some(page) = weak.upgrade() else { return };
            let imp = page.imp();
            if let Some(submit) = imp.submit.get() {
                submit(&imp.address.text(), &imp.user.text(), &imp.password.text());
            }
        });
        // The first empty one, once it is on the screen.
        page.connect_map(|page| {
            let imp = page.imp();
            let empty = |text: glib::GString| text.is_empty();
            match () {
                () if empty(imp.address.text()) => imp.address.grab_focus(),
                () if empty(imp.user.text()) => imp.user.grab_focus(),
                () => imp.password.grab_focus(),
            };
            if let Some(window) = page.root().and_downcast::<gtk::Window>() {
                window.set_default_widget(Some(&*imp.sign_in));
            }
        });
        page
    }

    fn check(&self) {
        let imp = self.imp();
        let filled =
            [imp.address.text(), imp.user.text(), imp.password.text()].iter().all(|text| !text.is_empty());
        imp.sign_in.set_sensitive(filled);
    }

    pub fn set_busy(&self, busy: bool) {
        let imp = self.imp();
        if busy {
            imp.busy.set_visible_child(&*imp.spinner);
            imp.error.set_visible(false);
        } else if let Some(label) = imp.busy.first_child() {
            imp.busy.set_visible_child(&label);
        }
        for row in [imp.address.upcast_ref::<gtk::Widget>(), imp.user.upcast_ref(), imp.password.upcast_ref()]
        {
            row.set_sensitive(!busy);
        }
        imp.sign_in.set_can_target(!busy);
    }

    pub fn fail(&self, words: &str, row: Row) {
        self.set_busy(false);
        let imp = self.imp();
        imp.error.set_label(words);
        imp.error.set_visible(true);
        let at_fault: Option<&gtk::Widget> = match row {
            Row::Address => Some(imp.address.upcast_ref()),
            Row::Password => Some(imp.password.upcast_ref()),
            Row::None => None,
        };
        if let Some(row) = at_fault {
            row.add_css_class("error");
            row.grab_focus();
        }
        self.announce(words, gtk::AccessibleAnnouncementPriority::High);
    }
}
