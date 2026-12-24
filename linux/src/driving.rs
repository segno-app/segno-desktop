//! Lets a test drive a development build over D-Bus, through the application's actions. Not in a release.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use gtk::{gio, glib, prelude::*};
use segno_client::{
    api::{Album, Cover},
    machine::lane::Load,
};

use crate::{app::App, context::Goto, names, pages::Section};

pub fn add_actions(app: &Rc<App>) {
    if !names::DEVELOPMENT {
        return;
    }
    let add = |name: &str, then: fn(&Rc<App>, &str)| {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(app);
        action.connect_activate(move |_, text| {
            let text = text.and_then(glib::Variant::str).unwrap_or_default();
            _ = weak.upgrade().map(|app| then(&app, text));
        });
        app.application.add_action(&action);
    };
    add("test-screenshot", |app, path| _ = app.shown_window().map(|window| picture(&window, path)));
    // What the keyboard is on: its kind, its name for a screen reader, its tooltip.
    add("test-focus", |app, _| {
        let focus = app.shown_window().and_then(|window| gtk::prelude::GtkWindowExt::focus(&window));
        if let Some(focus) = focus {
            let label = focus.downcast_ref::<gtk::Button>().and_then(gtk::Button::label);
            tracing::info!(kind = %focus.type_(), classes = ?focus.css_classes(), tip = ?focus.tooltip_text(), ?label, "focus");
        }
    });
    add("test-section", |app, name| {
        let shell = app.shown_window().and_then(|window| window.shell());
        _ = shell.zip(Section::from_name(name)).map(|(shell, section)| shell.go(section));
    });
    add("test-open", |app, what| {
        let Some((kind, id)) = what.split_once(' ') else { return };
        let page = match kind {
            "album" => Goto::Album(id.into()),
            "artist" => Goto::Artist(id.into()),
            _ => Goto::Playlist(id.into()),
        };
        _ = app.shown_window().map(|window| window.open(&page));
    });
    add("test-search", |app, text| {
        _ = app.shown_window().and_then(|window| window.shell()).map(|shell| shell.search_for(text))
    });
    // "album <id> <index> <ms>", or "station <id>".
    add("test-load", |app, what| {
        let mut words = what.split(' ');
        let (Some(context), Some(kind), Some(id)) = (app.running(), words.next(), words.next()) else {
            return;
        };
        let what = match kind {
            "album" => Load::Album(id.into()),
            "playlist" => Load::Playlist(id.into()),
            _ => Load::Station(id.into()),
        };
        let mut number = || words.next().and_then(|word| word.parse().ok()).unwrap_or(0);
        let (index, position_ms) = (number(), number());
        context.load(what, index as usize, position_ms);
    });
    // "<pixels a frame> <frames>" on the page in view. Says in the log how long the frames took.
    add("test-scroll", |app, how| {
        let Some((step, frames)) = how.split_once(' ') else { return };
        if let (Some(window), Ok(step), Ok(frames)) = (app.shown_window(), step.parse(), frames.parse()) {
            scroll(window.upcast_ref(), step, frames);
        }
    });
    add("test-size", |app, size| {
        let Some((width, height)) = size.split_once('x') else { return };
        if let (Some(window), Ok(width), Ok(height)) = (app.shown_window(), width.parse(), height.parse()) {
            window.set_default_size(width, height);
        }
    });
}

/// The window as it is drawn now, without the pointer.
fn picture(window: &impl IsA<gtk::Window>, path: &str) {
    let window = window.upcast_ref::<gtk::Window>();
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let (width, height) = (f64::from(window.width()), f64::from(window.height()));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, width, height);
    let texture =
        snapshot.to_node().zip(window.renderer()).map(|(node, renderer)| renderer.render_texture(node, None));
    if let Some(Err(error)) = texture.map(|texture| texture.save_to_png(path)) {
        tracing::error!(%error, "a screenshot");
    }
}

/// The longest of the scrollers in view.
fn scroller(widget: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
    let length = |scroller: &gtk::ScrolledWindow| scroller.vadjustment().upper() as i64;
    let mut best = widget.clone().downcast::<gtk::ScrolledWindow>().ok();
    let mut child = widget.first_child();
    while let Some(widget) = child {
        if widget.is_mapped() {
            best = best.into_iter().chain(scroller(&widget)).max_by_key(length);
        }
        child = widget.next_sibling();
    }
    best
}

fn scroll(window: &gtk::Widget, step: f64, frames: usize) {
    let Some(scroller) = scroller(window) else { return };
    // Where in a frame the time goes.
    if let Some(clock) = window.frame_clock() {
        let since = Rc::new(Cell::new(Instant::now()));
        let told = |name: &'static str| {
            let since = since.clone();
            move |_: &gtk::gdk::FrameClock| {
                let took = since.replace(Instant::now()).elapsed().as_millis();
                if took > 20 {
                    tracing::debug!(until = name, took, "slow");
                }
            }
        };
        clock.connect_before_paint(told("before-paint"));
        clock.connect_update(told("update"));
        clock.connect_layout(told("layout"));
        clock.connect_paint(told("paint"));
        clock.connect_after_paint(told("after-paint"));
    }
    let gaps = RefCell::new(Vec::<u128>::new());
    let last = Cell::new(Instant::now());
    window.add_tick_callback(move |_, _| {
        gaps.borrow_mut().push(last.replace(Instant::now()).elapsed().as_millis());
        let place = scroller.vadjustment();
        place.set_value(place.value() + step);
        if gaps.borrow().len() <= frames {
            return glib::ControlFlow::Continue;
        }
        let gaps = gaps.borrow();
        let mut sorted = gaps[1..].to_vec();
        sorted.sort_unstable();
        let worst: Vec<_> = (1..).zip(&gaps[1..]).filter(|(_, gap)| **gap > 50).collect();
        let (middle, longest) = (sorted[frames / 2], sorted[frames - 1]);
        tracing::info!(frames, middle, longest, ?worst, at = place.value(), of = place.upper(), "scrolled");
        glib::ControlFlow::Break
    });
}

/// With `SEGNO_APP_MANY`, as many albums as a large library has. Each copy has a cover of its own.
pub fn many(albums: Vec<Arc<Album>>) -> Vec<Arc<Album>> {
    let Some(count) = names::test_setting("SEGNO_APP_MANY").and_then(|count| count.parse().ok()) else {
        return albums;
    };
    let copy = |(index, album): (usize, &Arc<Album>)| {
        let mut album = Album::clone(album);
        album.id = format!("{}~{index}", album.id);
        if let Some(cover) = &mut album.cover {
            cover.id = format!("{}~{index}", cover.id);
        }
        Arc::new(album)
    };
    (0..count).zip(albums.iter().cycle()).map(copy).collect()
}

/// The cover that such a copy was made of.
pub fn original(cover: &Cover) -> Cover {
    let id = cover.id.split('~').next().unwrap_or_default();
    Cover { id: id.into(), ..cover.clone() }
}
