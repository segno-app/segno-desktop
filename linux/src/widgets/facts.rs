//! What is known about an album or artist beside its songs, in a row that unfolds. The app remembers for all pages
//! together whether it is open.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::pango;
use segno_client::api::ResumePoint;

use crate::{context::Context, playing::named_device, words};

type Rows = Vec<(&'static str, String)>;

pub struct Facts {
    pub widget: gtk::Box,
    /// All of it, hidden when nothing is known.
    list: gtk::ListBox,
    row: adw::ExpanderRow,
    grid: gtk::Grid,
    stopped: Stopped,
    genres: Rc<RefCell<Vec<String>>>,
    rows: RefCell<Rows>,
}

impl Facts {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let widget = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        let row = adw::ExpanderRow::builder().title("Details").use_markup(false).build();
        let grid = gtk::Grid::builder().row_spacing(7).column_spacing(14).css_classes(["facts"]).build();
        grid.set_margin_top(12);
        grid.set_margin_bottom(14);
        grid.set_margin_start(12);
        grid.set_margin_end(12);
        let stopped = Stopped::new();
        grid.attach(&stopped.name, 0, 0, 1, 1);
        grid.attach(&stopped.value, 1, 0, 1, 1);
        row.add_row(&gtk::ListBoxRow::builder().child(&grid).activatable(false).build());
        row.set_expanded(context.settings.get().facts_open);
        let (settings, genres) = (context.clone(), Rc::<RefCell<Vec<String>>>::default());
        let shown = genres.clone();
        row.connect_expanded_notify(move |row| {
            sum_up(row, &shown.borrow());
            settings.settings.change(|values| values.facts_open = row.is_expanded());
        });
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).visible(false).build();
        list.add_css_class("boxed-list");
        // Ubuntu's arrow points down where libadwaita's points up.
        let theme = list.settings().gtk_icon_theme_name().unwrap_or_default();
        if theme.starts_with("Yaru") {
            list.add_css_class("arrow-down");
        }
        list.append(&row);
        widget.append(&list);
        // Another page may have folded or unfolded it since.
        let (context, shown) = (context.clone(), row.downgrade());
        widget.connect_map(move |_| {
            let is_open = context.settings.get().facts_open;
            _ = shown.upgrade().map(|row| row.set_expanded(is_open));
        });
        Rc::new(Self { widget, list, row, grid, stopped, genres, rows: RefCell::default() })
    }

    /// Empty ones are left out.
    pub fn show(&self, genres: &[String], mut rows: Rows) {
        rows.retain(|(_, value)| !value.is_empty());
        if *self.genres.borrow() == genres && *self.rows.borrow() == rows {
            return;
        }
        // The first row is where the album was left.
        while self.grid.child_at(0, 1).is_some() {
            self.grid.remove_row(1);
        }
        let all = [("Genres", genres.join(", "))].into_iter().chain(rows.iter().cloned());
        for (row, (name, value)) in (1..).zip(all.filter(|(_, value)| !value.is_empty())) {
            let value = gtk::Label::builder().label(value).xalign(0.0).wrap(true).selectable(true).build();
            value.set_wrap_mode(pango::WrapMode::WordChar);
            value.set_can_focus(false);
            value.set_hexpand(true);
            self.grid.attach(&name_of(name), 0, row, 1, 1);
            self.grid.attach(&value, 1, row, 1, 1);
        }
        sum_up(&self.row, genres);
        self.genres.replace(genres.to_vec());
        self.rows.replace(rows);
        self.appear();
    }

    /// Where and when an unfinished album was left.
    pub fn show_stopped(&self, resume: Option<&ResumePoint>, own_device: &str) {
        self.stopped.show(resume, own_device);
        self.appear();
    }

    fn appear(&self) {
        let is_known = !self.genres.borrow().is_empty() || !self.rows.borrow().is_empty();
        self.list.set_visible(is_known || self.stopped.value.get_visible());
    }
}

/// The first genres, while their own row is folded away.
fn sum_up(row: &adw::ExpanderRow, genres: &[String]) {
    let count = if row.is_expanded() { 0 } else { 3 };
    row.set_subtitle(&genres.iter().take(count).cloned().collect::<Vec<_>>().join(", "));
}

/// The glyph of the device, then "3 days ago".
struct Stopped {
    name: gtk::Label,
    value: gtk::Box,
    device: gtk::Image,
    time: gtk::Label,
}

impl Stopped {
    fn new() -> Self {
        let value = gtk::Box::builder().spacing(6).visible(false).build();
        value.set_accessible_role(gtk::AccessibleRole::Group);
        let (device, time) = (gtk::Image::builder().pixel_size(14).build(), gtk::Label::new(None));
        time.set_ellipsize(pango::EllipsizeMode::End);
        value.append(&device);
        value.append(&time);
        let name = name_of("Stopped");
        name.set_visible(false);
        Self { name, value, device, time }
    }

    fn show(&self, resume: Option<&ResumePoint>, own_device: &str) {
        let writer = resume.and_then(|resume| resume.updated_by.as_ref());
        let device = writer.and_then(|writer| named_device(writer, own_device));
        let time = resume.and_then(|resume| resume.updated_at).map(words::ago).unwrap_or_default();
        // "Now" alone would say that it plays.
        let time = if time == "now" { "Just now".into() } else { words::capital(&time) };
        let name = device.map(|(_, name)| name).unwrap_or_default();
        let is_known = device.is_some() || !time.is_empty();
        self.name.set_visible(is_known);
        self.value.set_visible(is_known);
        self.device.set_visible(device.is_some());
        self.device.set_icon_name(device.map(|(icon, _)| icon));
        self.device.set_tooltip_text(Some(name).filter(|name| !name.is_empty()));
        self.time.set_label(if time.is_empty() { name } else { &time });
        let spoken = ["Stopped", &time, name].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
        self.value.update_property(&[gtk::accessible::Property::Label(&spoken.join(", "))]);
    }
}

fn name_of(name: &str) -> gtk::Label {
    let name = gtk::Label::builder().label(name).xalign(0.0).yalign(0.0).width_request(88).build();
    name.add_css_class("dim-label");
    name
}
