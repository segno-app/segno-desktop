//! DJ and Play On: lists to pick one from.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{glib, prelude::*};
use segno_client::{
    library::Station,
    machine::lane::{Load, Press},
};

use crate::{
    context::Context,
    playing::device_icon,
    state::{About, State},
};

/// One line of such a list.
pub struct Choice {
    pub picture: gtk::Widget,
    pub title: String,
    pub subtitle: String,
    pub on: bool,
    pub possible: bool,
    pub tooltip: String,
}

pub fn icon(name: &str, class: &str) -> gtk::Widget {
    let icon = gtk::Image::from_icon_name(name);
    icon.set_width_request(24);
    if !class.is_empty() {
        icon.add_css_class(class);
    }
    icon.upcast()
}

/// Rows with a picture, two lines and a check, of the class `check`, on the chosen one.
pub fn choices(list: &gtk::ListBox, choices: Vec<Choice>, height: i32, check: &str) {
    list.remove_all();
    for choice in choices {
        let words = gtk::Box::new(gtk::Orientation::Vertical, 1);
        words.set_valign(gtk::Align::Center);
        words.set_hexpand(true);
        let label = |text: &str| {
            let label = gtk::Label::builder().label(text).xalign(0.0).build();
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label
        };
        let title = label(&choice.title);
        if choice.on {
            title.set_css_classes(&["accent", "heading"]);
        }
        words.append(&title);
        if !choice.subtitle.is_empty() {
            let subtitle = label(&choice.subtitle);
            subtitle.set_css_classes(&["caption", "dim-label"]);
            words.append(&subtitle);
        }
        let row = gtk::Box::builder().spacing(12).height_request(height).build();
        row.append(&choice.picture);
        row.append(&words);
        if choice.on {
            let mark = gtk::Image::from_icon_name("object-select-symbolic");
            mark.set_css_classes(&[check]);
            row.append(&mark);
        }
        let row = gtk::ListBoxRow::builder().child(&row).sensitive(choice.possible).build();
        if !choice.tooltip.is_empty() {
            row.set_tooltip_text(Some(&choice.tooltip));
        }
        list.append(&row);
    }
}

fn popover(title: &str, subtitle: &str, width: i32) -> (gtk::Popover, gtk::ListBox) {
    let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    head.set_css_classes(&["pick-head"]);
    head.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build());
    if !subtitle.is_empty() {
        let words =
            gtk::Label::builder().label(subtitle).xalign(0.0).css_classes(["caption", "dim-label"]).build();
        head.append(&words);
    }
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).width_request(width).build();
    list.add_css_class("pick");
    let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
    all.append(&head);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(360)
        .child(&list)
        .build();
    all.append(&scroller);
    (gtk::Popover::builder().child(&all).build(), list)
}

/// An icon that can say what is on, with its name. Its popover is made anew each time it opens.
#[derive(Clone)]
struct Picker {
    widget: gtk::MenuButton,
    icon: gtk::Image,
    name: gtk::Label,
    /// There may be no room for the name.
    room: gtk::Box,
}

impl Picker {
    fn new(make: impl Fn() -> gtk::Popover + 'static) -> Self {
        let icon = gtk::Image::new();
        // A longer name ends in dots. It is in the tooltip.
        let name =
            gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(14).build();
        name.add_css_class("heading");
        name.set_margin_start(7);
        let room = gtk::Box::default();
        room.append(&name);
        let inside = gtk::Box::builder().halign(gtk::Align::Center).build();
        inside.append(&icon);
        inside.append(&room);
        let widget = gtk::MenuButton::builder().child(&inside).valign(gtk::Align::Center).build();
        widget.set_css_classes(&["flat", "picker"]);
        widget.set_create_popup_func(move |button| button.set_popover(Some(&make())));
        Self { widget, icon, name, room }
    }

    /// `what` is the button, `name` what is on.
    fn show(&self, icon: &str, what: &str, name: Option<&str>, off: &str) {
        self.icon.set_icon_name(Some(icon));
        self.call(name, "on");
        self.say(what, name, off);
    }

    /// `class` is there while there is a name.
    fn call(&self, name: Option<&str>, class: &str) {
        self.name.set_visible(name.is_some());
        self.name.set_label(name.unwrap_or_default());
        if name.is_some() { self.widget.add_css_class(class) } else { self.widget.remove_css_class(class) }
    }

    /// The tooltip, also for a screen reader.
    fn say(&self, what: &str, name: Option<&str>, off: &str) {
        let words = name.map_or_else(|| off.to_owned(), |name| format!("{what}: {name}"));
        self.widget.set_tooltip_text(Some(&words));
        self.widget.update_property(&[gtk::accessible::Property::Label(&words)]);
    }

    fn set_named(&self, named: bool) {
        self.room.set_visible(named);
    }
}

fn station_icon(keyword: &str) -> &'static str {
    match keyword {
        "sparkle" => "segno-sparkle-symbolic",
        "heart" => "segno-heart-symbolic",
        "leaf" => "segno-leaf-symbolic",
        "bolt" => "segno-bolt-symbolic",
        _ => "segno-dj-symbolic",
    }
}

fn station_choices(stations: &[Station], now: Option<&str>) -> Vec<Choice> {
    let is_on = |station: &Station| now == Some(&station.id);
    let choice = |station: &Station| Choice {
        picture: icon(station_icon(&station.icon), if is_on(station) { "accent" } else { "dim-label" }),
        title: station.name.clone(),
        subtitle: if station.album_count == 0 {
            "Nothing to play yet".into()
        } else {
            station.summary.clone()
        },
        on: is_on(station),
        possible: station.album_count > 0,
        tooltip: station.description.clone(),
    };
    stations.iter().map(choice).collect()
}

pub fn dj_popover(context: &Rc<Context>) -> gtk::Popover {
    let (popover, list) = popover("DJ", "Let Segno's DJ pick your music, one album at a time.", 320);
    // What is known at once, so that it opens in its size.
    let known = context.stations.borrow().clone();
    choices(&list, station_choices(&known, context.state.station().as_deref()), 48, "");
    let stations = Rc::new(RefCell::new(known));
    let (shown, filled, weak) = (stations.clone(), list.downgrade(), Rc::downgrade(context));
    let reading = context.library().stations();
    glib::spawn_future_local(async move {
        let answer = reading.await;
        let (Some(list), Some(context)) = (filled.upgrade(), weak.upgrade()) else { return };
        if let Ok(answer) = answer {
            context.remember_stations(&answer);
            if *shown.borrow() != answer {
                choices(&list, station_choices(&answer, context.state.station().as_deref()), 48, "");
                shown.replace(answer);
            }
        } else if shown.borrow().is_empty() {
            let row =
                gtk::Label::builder().label("Segno did not answer").margin_top(12).margin_bottom(12).build();
            list.append(&gtk::ListBoxRow::builder().child(&row).sensitive(false).build());
        }
    });
    let context = context.clone();
    let closed = popover.downgrade();
    list.connect_row_activated(move |_, row| {
        let index = usize::try_from(row.index()).unwrap_or_default();
        if let Some(station) = stations.borrow().get(index) {
            context.load(Load::Station(station.id.clone()), 0, 0);
        }
        _ = closed.upgrade().map(|popover| popover.popdown());
    });
    popover
}

/// The running DJ's name stands beside the icon, in the ink of the buttons around it. A tinted name is another device.
pub struct DjButton {
    pub widget: gtk::MenuButton,
    picker: Picker,
}

impl DjButton {
    pub fn new(context: &Rc<Context>) -> Self {
        let weak = Rc::downgrade(context);
        let picker =
            Picker::new(move || weak.upgrade().map(|context| dj_popover(&context)).unwrap_or_default());
        picker.icon.set_icon_name(Some("segno-dj-symbolic"));
        picker.name.set_max_width_chars(12);
        let (weak, shown) = (Rc::downgrade(context), picker.clone());
        let show = move || {
            // Until it is known, nothing stands there.
            let name = weak.upgrade().and_then(|context| context.station_name());
            shown.call(name.as_deref(), "named");
            shown.say("DJ", name.as_deref(), "DJ");
        };
        show();
        context.state.on(About::Live, &picker.widget, move |_, _| show());
        Self { widget: picker.widget.clone(), picker }
    }

    pub fn set_named(&self, named: bool) {
        self.picker.set_named(named);
    }

    /// Seen while a DJ is on.
    pub fn name(&self) -> &gtk::Label {
        &self.picker.name
    }
}

fn play_on(context: &Rc<Context>) -> gtk::Popover {
    let (popover, list) = popover("Play On", "", 270);
    let view = context.state.view();
    let own = context.state.own_device();
    let devices: Vec<_> = view.players(own).into_iter().cloned().collect();
    let output = context.state.output().map_or(own.to_owned(), |device| device.device_id);
    let rows = devices.iter().map(|device| {
        let on = device.device_id == output;
        let subtitle = match () {
            () if on && context.state.plays() => "Playing",
            () if on && context.state.now().is_some() => "Paused",
            () => "",
        };
        Choice {
            picture: icon(device_icon(device.kind), if on { "accent" } else { "" }),
            title: if device.device_id == own { "This Computer".into() } else { device.device_name.clone() },
            subtitle: subtitle.into(),
            on,
            possible: true,
            tooltip: String::new(),
        }
    });
    choices(&list, rows.collect(), 44, "accent");
    let (context, closed) = (context.clone(), popover.downgrade());
    list.connect_row_activated(move |_, row| {
        let index = usize::try_from(row.index()).unwrap_or_default();
        if let Some(device) = devices.get(index).filter(|device| device.device_id != output) {
            context.press(Press::Transfer { device_id: device.device_id.clone() });
        }
        _ = closed.upgrade().map(|popover| popover.popdown());
    });
    popover
}

/// Play On, and beside it the volume. While another device plays, that device's button stands in the place of both,
/// because the volume is this computer's only.
pub struct Output {
    pub button: gtk::MenuButton,
    volume: gtk::Widget,
    picker: Picker,
    /// How wide the device's button is at least, and the room it leaves at its end.
    place: Cell<(i32, i32)>,
}

impl Output {
    pub fn new(context: &Rc<Context>, volume: &impl IsA<gtk::Widget>) -> Rc<Self> {
        let weak = Rc::downgrade(context);
        let picker = Picker::new(move || weak.upgrade().map(|context| play_on(&context)).unwrap_or_default());
        let output = Rc::new(Self {
            button: picker.widget.clone(),
            volume: volume.clone().upcast(),
            picker,
            place: Cell::default(),
        });
        let shown = Rc::downgrade(&output);
        let follow = move |_: &gtk::MenuButton, state: &State| {
            _ = shown.upgrade().map(|output| output.show(state));
        };
        context.state.on(About::Live, &output.button, follow);
        output.show(&context.state);
        output
    }

    /// Without `named` there is only room for the glyph.
    pub fn set_place(&self, width: i32, end: i32, named: bool) {
        self.picker.set_named(named);
        self.place.set((width, end));
        self.take_place();
    }

    fn show(&self, state: &State) {
        let other = state.output();
        let icon = other.as_ref().map_or("computer-symbolic", |device| device_icon(device.kind));
        let name = other.as_ref().map(|device| device.device_name.as_str());
        self.picker.show(icon, "Play On", name, "Play On: This Computer");
        self.button.set_sensitive(state.now().is_some());
        let focus = self.volume.root().and_then(|root| root.focus());
        let had_focus = focus.is_some_and(|focus| focus.is_ancestor(&self.volume));
        self.volume.set_visible(other.is_none());
        self.take_place();
        if had_focus && other.is_some() {
            self.button.grab_focus();
        }
    }

    fn take_place(&self) {
        let is_other = !self.volume.get_visible();
        let (width, end) = if is_other { self.place.get() } else { (-1, 0) };
        self.button.set_width_request(width);
        self.button.set_margin_end(end);
    }
}
