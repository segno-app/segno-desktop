//! Previous, Play and Next, between Shuffle and Repeat. With a DJ, Dislike and Skip Album stand there instead, at the
//! same places (REQ-QUE-07).

use std::rc::Rc;

use gtk::{glib, prelude::*};
use segno_client::{api::Repeat, machine::lane::Press};

use crate::{
    context::Context,
    state::{About, State},
};

/// The five in Now Playing: 88 from centre to centre.
const WIDEST: i32 = 440;

pub struct Transport {
    context: Rc<Context>,
    pub widget: gtk::Widget,
    pub shuffle: gtk::ToggleButton,
    pub repeat: gtk::ToggleButton,
    previous: gtk::Button,
    play: gtk::Button,
    /// Play and Pause, of which one is seen.
    signs: [gtk::Image; 2],
    next: gtk::Button,
    /// Had the focus when it could not be pressed any more.
    waits: glib::WeakRef<gtk::Widget>,
}

impl Transport {
    /// `large` is the one of Now Playing.
    pub fn new(context: &Rc<Context>, large: bool) -> Rc<Self> {
        let button = |icon: &str, tip: &str, classes: &[&str], then: fn(&Rc<Context>)| {
            let button = gtk::Button::from_icon_name(icon);
            button.set_tooltip_text(Some(tip));
            button.set_valign(gtk::Align::Center);
            button.set_css_classes(classes);
            let context = context.clone();
            button.connect_clicked(move |_| then(&context));
            button
        };
        let toggle = |classes: &[&str], then: fn(&Rc<Context>)| {
            let button = gtk::ToggleButton::builder().valign(gtk::Align::Center).build();
            button.set_css_classes(classes);
            let context = context.clone();
            button.connect_clicked(move |button| {
                // The queue says whether it is on, not the press.
                button.set_active(!button.is_active());
                then(&context);
            });
            button
        };
        let side: &[&str] = if large { &["flat", "circular", "muted"] } else { &["flat", "muted"] };
        let skip: &[&str] = if large { &["flat", "circular", "np-skip"] } else { &["flat"] };
        let main = if large { "play-np" } else { "play-bar" };
        let shuffle = toggle(side, |context| {
            if context.state.is_dj() {
                return context.dislike();
            }
            let on = context.state.view().queue.as_ref().is_some_and(|queue| queue.shuffle);
            context.press(Press::Shuffle(!on));
        });
        let previous = button("media-skip-backward-symbolic", "Previous", skip, |context| {
            context.press(Press::Previous)
        });
        let play = button(
            "media-playback-start-symbolic",
            "Play",
            &["suggested-action", "circular", main],
            |context| {
                context.play_or_pause();
            },
        );
        let signs = ["media-playback-start-symbolic", "media-playback-pause-symbolic"].map(|icon| {
            gtk::Image::builder().icon_name(icon).css_classes(["sign"]).halign(gtk::Align::Center).build()
        });
        let both = gtk::Overlay::builder().child(&signs[0]).build();
        both.add_overlay(&signs[1]);
        play.set_child(Some(&both));
        play.add_css_class("image-button");
        let next = button("media-skip-forward-symbolic", "Next", skip, |context| context.press(Press::Next));
        let repeat = toggle(side, |context| {
            if context.state.is_dj() {
                return context.skip_album();
            }
            let now = context.state.view().queue.as_ref().map(|queue| queue.repeat).unwrap_or_default();
            context.press(Press::Repeat(match now {
                Repeat::Off => Repeat::All,
                Repeat::All => Repeat::One,
                Repeat::One => Repeat::Off,
            }));
        });
        let row = gtk::Box::builder().spacing(if large { 0 } else { 6 }).valign(gtk::Align::Center).build();
        for button in [shuffle.upcast_ref::<gtk::Button>(), &previous, &play, &next, repeat.upcast_ref()] {
            row.append(button);
            if large {
                button.set_halign(gtk::Align::Center);
            }
        }
        let widget = if large {
            // Each in the middle of a fifth, so that they stand evenly whatever their sizes are.
            row.set_homogeneous(true);
            let clamp = adw::Clamp::builder().unit(adw::LengthUnit::Px).child(&row);
            clamp.maximum_size(WIDEST).tightening_threshold(WIDEST).build().upcast()
        } else {
            row.upcast::<gtk::Widget>()
        };
        let transport = Rc::new(Self {
            context: context.clone(),
            widget,
            shuffle,
            repeat,
            previous,
            play,
            signs,
            next,
            waits: glib::WeakRef::new(),
        });
        let shown = Rc::downgrade(&transport);
        let follow =
            move |_: &gtk::Widget, state: &State| _ = shown.upgrade().map(|transport| transport.show(state));
        context.state.on(About::Live, &transport.widget, follow);
        transport.show(&context.state);
        transport
    }

    /// A button that cannot be pressed loses the focus. It gets it back when it can, unless something else has it.
    fn keep_focus(&self, had: Option<gtk::Widget>) {
        let own = had.filter(|had| had.is_ancestor(&self.widget) && !had.is_sensitive());
        if own.is_some() {
            self.waits.set(own.as_ref());
        }
        let Some(waits) = self.waits.upgrade().filter(WidgetExt::is_sensitive) else { return };
        self.waits.set(gtk::Widget::NONE);
        if waits.is_mapped() && waits.root().is_some_and(|root| root.focus().is_none()) {
            waits.grab_focus();
        }
    }

    fn show(&self, state: &State) {
        let view = state.view();
        let queue = view.queue.as_ref();
        let dj = state.is_dj();
        let plays = state.plays();
        for (sign, is_seen) in self.signs.iter().zip([!plays, plays]) {
            if is_seen { sign.add_css_class("seen") } else { sign.remove_css_class("seen") }
        }
        let tip = if plays { "Pause" } else { "Play" };
        self.play.set_tooltip_text(Some(tip));
        self.play.update_property(&[gtk::accessible::Property::Label(tip)]);

        let shuffles = queue.is_some_and(|queue| queue.shuffle);
        let repeats = queue.map(|queue| queue.repeat).unwrap_or_default();
        let (left, right) = if dj {
            (
                ("segno-dislike-symbolic", "Dislike This Album", self.context.shows_dislike()),
                ("segno-skip-album-symbolic", "Skip Album", false),
            )
        } else {
            let (icon, tip) = match repeats {
                Repeat::Off => ("media-playlist-repeat-symbolic", "Repeat"),
                Repeat::All => ("media-playlist-repeat-symbolic", "Repeat the Queue"),
                Repeat::One => ("media-playlist-repeat-song-symbolic", "Repeat This Song"),
            };
            let shuffle = ("media-playlist-shuffle-symbolic", "Shuffle", shuffles);
            (shuffle, (icon, tip, repeats != Repeat::Off))
        };
        for (button, (icon, tip, on)) in [(&self.shuffle, left), (&self.repeat, right)] {
            button.set_icon_name(icon);
            button.set_tooltip_text(Some(tip));
            button.set_active(on);
            if dj {
                button.remove_css_class("mode")
            } else {
                button.add_css_class("mode")
            }
            button.update_property(&[gtk::accessible::Property::Label(tip)]);
        }
        let focus = self.widget.root().and_then(|root| root.focus());
        let has_song = state.now().is_some();
        self.next.set_sensitive(state.can_go_next());
        self.previous.set_sensitive(state.can_go_back());
        self.play.set_sensitive(has_song);
        let can_press = !dj || self.context.can_skip_album();
        // Lit it takes no press either, but a dimmed button would not look lit.
        self.shuffle.set_sensitive(has_song && (can_press || self.context.shows_dislike()));
        self.repeat.set_sensitive(has_song && can_press);
        self.keep_focus(focus);
    }
}
