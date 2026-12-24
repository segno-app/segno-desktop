//! Play with its menu, on every detail page. It reads Pause while the page's own music plays.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;

use crate::{
    context::Context,
    menu::{self, Menu},
    state::{About, State},
    thing::Thing,
};

pub struct PlayButton {
    pub widget: adw::SplitButton,
    context: Rc<Context>,
    content: adw::ButtonContent,
    thing: RefCell<Option<Thing>>,
    /// What the menu was made for.
    menu: RefCell<Option<(Thing, bool)>>,
}

impl PlayButton {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let content = adw::ButtonContent::builder().use_underline(true).build();
        let widget = adw::SplitButton::builder().child(&content).valign(gtk::Align::Center).build();
        widget.set_dropdown_tooltip("More Ways to Play");
        let button = Rc::new(Self {
            widget,
            context: context.clone(),
            content,
            thing: RefCell::default(),
            menu: RefCell::default(),
        });
        let clicked = Rc::downgrade(&button);
        button.widget.connect_clicked(move |_| _ = clicked.upgrade().map(|button| button.click()));
        let marked = Rc::downgrade(&button);
        context
            .state
            .on(About::Live, &button.widget, move |_, _| _ = marked.upgrade().map(|button| button.mark()));
        button
    }

    pub fn show(&self, thing: &Thing) {
        self.thing.replace(Some(thing.clone()));
        self.mark();
    }

    fn click(&self) {
        let Some(thing) = self.thing.borrow().clone() else { return };
        if self.is_now(&thing) { self.context.play_or_pause() } else { self.context.play(&thing) }
    }

    /// Any queue can hold an album. Only its own queue is the playlist.
    fn is_now(&self, thing: &Thing) -> bool {
        thing.is_now(&self.context.state)
    }

    fn mark(&self) {
        let thing = self.thing.borrow();
        let Some(thing) = &*thing else { return };
        let state: &State = &self.context.state;
        let now = self.is_now(thing);
        let (icon, words) = match () {
            () if now && state.plays() => ("media-playback-pause-symbolic", "Pause".to_owned()),
            () if now => ("media-playback-start-symbolic", "Resume".into()),
            () => ("media-playback-start-symbolic", thing.start(state).words()),
        };
        self.content.set_icon_name(icon);
        self.content.set_label(&format!("_{words}"));

        // A new menu closes the one that is open.
        let made_for = Some((thing.clone(), words == "Play"));
        if *self.menu.borrow() == made_for {
            return;
        }
        self.menu.replace(made_for);
        let mut menu = Menu::default();
        let context = self.context.clone();
        match thing {
            Thing::Album(_) | Thing::Playlist(_) if words != "Play" => {
                let thing = thing.clone();
                menu.entry("Play from _Start", move || context.play_from_start(&thing));
                menu.line();
            }
            Thing::Artist(artist) if artist.release_count > 1 => {
                use segno_client::machine::lane::ArtistOrder::{Best, Newest};
                for (label, order) in [("Play _Newest", Newest), ("Play _Best Rated", Best)] {
                    let (context, thing) = (context.clone(), thing.clone());
                    menu.entry(label, move || menu::artist_load(&context, &thing, order, false));
                }
            }
            _ => {}
        }
        menu::enqueue_entries(&mut menu, &self.context, thing);
        // On the button itself the menu would not find what its entries do.
        let popover = gtk::PopoverMenu::from_model(Some(menu.model()));
        menu.serve(&popover);
        self.widget.set_popover(Some(&popover));
    }
}

/// The same size as Play beside it.
pub fn shuffle_button(then: impl Fn() + 'static) -> gtk::Button {
    let content = adw::ButtonContent::builder()
        .icon_name("media-playlist-shuffle-symbolic")
        .label("_Shuffle")
        .use_underline(true)
        .build();
    let button = gtk::Button::builder().child(&content).valign(gtk::Align::Center).build();
    button.connect_clicked(move |_| then());
    button
}
