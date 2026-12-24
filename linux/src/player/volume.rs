//! Mute and volume of this computer.

use std::{cell::Cell, rc::Rc};

use gtk::{glib, prelude::*};

use crate::{
    context::Context,
    state::{About, State},
};

/// `width` of the slider.
pub fn volume(context: &Rc<Context>, width: i32) -> gtk::Box {
    let mute = gtk::Button::builder().valign(gtk::Align::Center).css_classes(["flat"]).build();
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
    scale.set_draw_value(false);
    scale.add_css_class("volume");
    scale.set_width_request(width);
    scale.set_valign(gtk::Align::Center);
    scale.update_property(&[gtk::accessible::Property::Label("Volume")]);
    let widget = gtk::Box::builder().spacing(4).margin_end(6).build();
    widget.append(&mute);
    widget.append(&scale);

    let pressed = context.clone();
    mute.connect_clicked(move |_| {
        let (level, muted) = pressed.state.volume();
        // Unmuting silence would still be silence.
        pressed.client.volume(if muted && level < 0.05 { 0.3 } else { level }, !muted);
    });
    let following = Rc::new(Cell::new(false));
    let (moved, follows) = (context.clone(), following.clone());
    scale.connect_value_changed(move |scale| {
        if !follows.get() {
            moved.client.volume(scale.value(), false);
        }
    });
    let show = move |context: &Rc<Context>| {
        let (level, muted) = context.state.volume();
        following.set(true);
        scale.set_value(if muted { 0.0 } else { level });
        following.set(false);
        mute.set_icon_name(icon(level, muted));
        mute.set_tooltip_text(Some(if muted { "Unmute" } else { "Mute" }));
    };
    show(context);
    let weak = Rc::downgrade(context);
    context.state.on(About::Volume, &widget, move |_, _| _ = weak.upgrade().map(|context| show(&context)));
    turn(&widget, context);
    widget
}

/// The same behind a button, for where there is no room.
pub fn volume_button(context: &Rc<Context>) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder().tooltip_text("Volume").valign(gtk::Align::Center).build();
    button.set_popover(Some(&gtk::Popover::builder().child(&volume(context, 180)).build()));
    let show = |button: &gtk::MenuButton, state: &State| {
        let (level, muted) = state.volume();
        button.set_icon_name(icon(level, muted));
    };
    show(&button, &context.state);
    context.state.on(About::Volume, &button, show);
    turn(&button, context);
    button
}

fn icon(level: f64, muted: bool) -> &'static str {
    match level {
        _ if muted || level <= 0.0 => "audio-volume-muted-symbolic",
        ..0.34 => "audio-volume-low-symbolic",
        ..0.67 => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    }
}

/// The wheel changes it anywhere on the widget.
fn turn(widget: &impl IsA<gtk::Widget>, context: &Rc<Context>) {
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let turned = context.clone();
    wheel.connect_scroll(move |_, _, down| {
        turned.change_volume(if down > 0.0 { -0.05 } else { 0.05 });
        glib::Propagation::Stop
    });
    widget.add_controller(wheel);
}
