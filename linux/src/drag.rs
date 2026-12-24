//! Dragging music into the queue, and songs within it (REQ-BRW-08, REQ-QUE-03).

use std::rc::Rc;

use gtk::{gdk, glib, pango, prelude::*};
use segno_client::api::Cover;

use crate::{context::Context, thing::Thing, widgets::cover::CoverView, words};

#[derive(Debug, Clone, PartialEq)]
pub enum Dragged {
    /// From a page. Several are songs.
    Things(Vec<Thing>),
    /// Songs of the queue, by place.
    Queue { indices: Vec<usize>, song_ids: Vec<String> },
}

/// What is dragged, with what stands beside the pointer.
pub struct Load {
    pub what: Dragged,
    pub title: String,
    pub cover: Option<Cover>,
}

impl Load {
    pub fn of(things: Vec<Thing>) -> Option<Self> {
        let first = things.first()?;
        let title = if things.len() > 1 { words::songs(things.len()) } else { first.title().to_owned() };
        Some(Self { title, cover: first.cover().cloned(), what: Dragged::Things(things) })
    }
}

/// `what` is asked when a drag begins.
pub fn source(
    widget: &impl IsA<gtk::Widget>,
    context: &Rc<Context>,
    what: impl Fn() -> Option<Load> + 'static,
) {
    let source = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE).build();
    let title = Rc::new(std::cell::RefCell::new(None));
    let asked = title.clone();
    source.connect_prepare(move |_, _, _| {
        let load = what()?;
        asked.replace(Some((load.title, load.cover)));
        Some(gdk::ContentProvider::for_value(&glib::BoxedAnyObject::new(load.what).to_value()))
    });
    let weak = Rc::downgrade(context);
    source.connect_drag_begin(move |_, drag| {
        let (Some(context), Some((title, cover))) = (weak.upgrade(), title.take()) else { return };
        let picture = CoverView::sized(&context.pictures, 28);
        picture.show(cover.as_ref(), "segno-music-symbolic");
        let label = gtk::Label::builder().label(&title).max_width_chars(32).css_classes(["heading"]).build();
        label.set_ellipsize(pango::EllipsizeMode::End);
        let both = gtk::Box::builder().spacing(10).css_classes(["dragged"]).build();
        both.append(&picture);
        both.append(&label);
        if let Ok(icon) = gtk::DragIcon::for_drag(drag).downcast::<gtk::DragIcon>() {
            icon.set_child(Some(&both));
        }
        // Below the pointer and to its right, so that the line of a drop stays in sight.
        drag.set_hotspot(-14, -16);
    });
    widget.add_controller(source);
}

pub fn dropped(value: &glib::Value) -> Option<Dragged> {
    let object = value.get::<glib::BoxedAnyObject>().ok()?;
    let dragged = object.try_borrow::<Dragged>().ok()?;
    Some(dragged.clone())
}
