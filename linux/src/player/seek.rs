//! The place in the song, and dragging it to another one.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{gdk, glib, prelude::*};
use segno_client::machine::lane::Press;

use crate::{context::Context, state::About, words};

const TICK: Duration = Duration::from_millis(250);
/// After a key or the wheel, the seek waits for more of them.
const PAUSE: Duration = Duration::from_millis(350);

pub struct Seek {
    pub scale: gtk::Scale,
    pub elapsed: gtk::Label,
    pub total: gtk::Label,
    context: Rc<Context>,
    /// Where the user has moved it to, until the seek is sent.
    moved: Cell<Option<u64>>,
    held: Cell<bool>,
    /// The song it was moved in.
    song: RefCell<String>,
    waiting: RefCell<Option<glib::SourceId>>,
}

impl Seek {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 5_000.0);
        scale.set_draw_value(false);
        scale.set_valign(gtk::Align::Center);
        scale.adjustment().set_page_increment(30_000.0);
        scale.update_property(&[gtk::accessible::Property::Label("Position")]);
        let label = || {
            let label = gtk::Label::builder().css_classes(["dim-label", "numeric", "time"]).build();
            // Wide enough for ten minutes, so that nothing moves.
            label.set_width_chars(4);
            label
        };
        let (elapsed, total) = (label(), label());
        elapsed.set_xalign(1.0);
        total.set_xalign(0.0);
        let context = context.clone();
        let (moved, held) = (Cell::default(), Cell::default());
        let seek = Rc::new(Self {
            scale,
            elapsed,
            total,
            context,
            moved,
            held,
            song: RefCell::default(),
            waiting: RefCell::default(),
        });

        let weak = Rc::downgrade(&seek);
        seek.scale.connect_change_value(move |_, _, value| {
            if let Some(seek) = weak.upgrade() {
                seek.move_to(value.max(0.0) as u64);
            }
            glib::Propagation::Proceed
        });
        // The scale keeps presses to itself, so its button is watched before it.
        let button = gtk::EventControllerLegacy::new();
        button.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&seek);
        button.connect_event(move |_, event| {
            if let Some(seek) = weak.upgrade() {
                match event.event_type() {
                    gdk::EventType::ButtonPress | gdk::EventType::TouchBegin => seek.held.set(true),
                    gdk::EventType::ButtonRelease
                    | gdk::EventType::TouchEnd
                    | gdk::EventType::TouchCancel => {
                        seek.held.set(false);
                        let sent = Rc::downgrade(&seek);
                        // After the scale has taken it.
                        glib::idle_add_local_once(move || _ = sent.upgrade().map(|seek| seek.send()));
                    }
                    _ => {}
                }
            }
            glib::Propagation::Proceed
        });
        seek.scale.add_controller(button);

        let weak = Rc::downgrade(&seek);
        glib::timeout_add_local(TICK, move || match weak.upgrade() {
            Some(seek) => {
                if seek.scale.is_mapped() {
                    seek.follow();
                }
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        let weak = Rc::downgrade(&seek);
        seek.context
            .state
            .on(About::Live, &seek.scale, move |_, _| _ = weak.upgrade().map(|seek| seek.follow()));
        seek.follow();
        seek
    }

    fn move_to(self: &Rc<Self>, to: u64) {
        let now = self.context.state.now().as_ref().map(|now| (now.song_id.clone(), now.duration_ms));
        let Some((song_id, length)) = now else { return };
        let to = if length > 0 { to.min(length) } else { to };
        if self.moved.replace(Some(to)).is_none() {
            self.song.replace(song_id);
        }
        self.elapsed.set_label(&words::clock(to));
        if self.held.get() {
            return;
        }
        let weak = Rc::downgrade(self);
        let waiting = glib::timeout_add_local_once(PAUSE, move || {
            if let Some(seek) = weak.upgrade() {
                seek.waiting.take();
                seek.send();
            }
        });
        if let Some(before) = self.waiting.replace(Some(waiting)) {
            before.remove();
        }
    }

    fn send(&self) {
        self.follow();
        if let Some(position_ms) = self.moved.take() {
            self.context.press(Press::Seek { position_ms });
        }
    }

    /// The part of the song that has played, from 0 to 1.
    pub fn part(&self) -> f64 {
        let upper = self.scale.adjustment().upper();
        if upper > 0.0 { self.scale.value() / upper } else { 0.0 }
    }

    pub fn follow(&self) {
        let state = &self.context.state;
        if self.moved.get().is_some() {
            if state.now().as_ref().is_some_and(|now| now.song_id == *self.song.borrow()) {
                return;
            }
            // It was meant for the song before.
            self.moved.take();
        }
        let length = state.now().as_ref().map_or(0, |now| now.duration_ms);
        let position = state.place().map_or(0, |place| place.position(self.context.client.steady_now()));
        let position = if length > 0 { position.min(length) } else { position };
        self.scale.set_sensitive(length > 0 && state.can_go_back());
        self.scale.set_range(0.0, length.max(1) as f64);
        self.scale.set_value(position as f64);
        self.elapsed.set_label(&words::clock(position));
        self.total.set_label(&words::song_length(length));
        self.scale.update_property(&[gtk::accessible::Property::ValueText(&words::clock(position))]);
    }
}
