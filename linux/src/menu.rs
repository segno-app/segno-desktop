//! The one menu of each kind of thing, by right click, long press and the menu key (REQ-BRW-07).

use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*};
use segno_client::machine::lane::{ArtistOrder, Load, Press};

use crate::{
    context::{Context, Goto},
    pages::Page,
    preferences,
    thing::{Start, Thing},
};

/// What Play does instead, where a thing stands in a list that is played as a whole.
pub type Play = Rc<dyn Fn()>;

/// `what` says which thing is at this place of the widget.
pub fn attach(
    widget: &impl IsA<gtk::Widget>,
    context: &Rc<Context>,
    what: impl Fn(f64, f64) -> Option<(Thing, Option<Play>)> + 'static,
) {
    let (context, weak) = (Rc::downgrade(context), widget.upcast_ref::<gtk::Widget>().downgrade());
    attach_with(widget, move |x, y| {
        let context = context.upgrade()?;
        let (thing, play) = what(x, y)?;
        let on = weak.upgrade()?.ancestor(Page::static_type()).and_downcast::<Page>();
        Some(build(&context, &thing, play, on.as_ref()))
    });
}

/// `make` makes the menu for this place of the widget.
pub fn attach_with(widget: &impl IsA<gtk::Widget>, make: impl Fn(f64, f64) -> Option<Menu> + 'static) {
    let weak = widget.upcast_ref::<gtk::Widget>().downgrade();
    let open = Rc::new(move |at: Option<(f64, f64)>| {
        let Some(widget) = weak.upgrade() else { return false };
        let (x, y) = at.unwrap_or((f64::from(widget.width()) / 2.0, f64::from(widget.height()) / 2.0));
        let Some(menu) = make(x, y) else { return false };
        show(&widget, x, y, &menu);
        true
    });
    let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    let opens = open.clone();
    click.connect_pressed(move |click, _, x, y| {
        if opens(Some((x, y))) {
            click.set_state(gtk::EventSequenceState::Claimed);
        }
    });
    widget.add_controller(click);
    let press = gtk::GestureLongPress::builder().touch_only(true).build();
    let opens = open.clone();
    press.connect_pressed(move |press, x, y| {
        if opens(Some((x, y))) {
            press.set_state(gtk::EventSequenceState::Claimed);
        }
    });
    widget.add_controller(press);
    let keys = gtk::ShortcutController::new();
    let trigger = gtk::ShortcutTrigger::parse_string("Menu|<Shift>F10");
    let action = gtk::CallbackAction::new(move |_, _| {
        if open(None) { glib::Propagation::Stop } else { glib::Propagation::Proceed }
    });
    keys.add_shortcut(gtk::Shortcut::new(trigger, Some(action)));
    widget.add_controller(keys);
}

/// A menu and what its entries do.
pub struct Menu {
    model: gio::Menu,
    section: gio::Menu,
    actions: gio::SimpleActionGroup,
    count: u32,
}

impl Default for Menu {
    fn default() -> Self {
        let menu = Self {
            model: gio::Menu::new(),
            section: gio::Menu::new(),
            actions: gio::SimpleActionGroup::new(),
            count: 0,
        };
        menu.model.append_section(None, &menu.section);
        menu
    }
}

impl Menu {
    pub fn entry(&mut self, label: &str, then: impl Fn() + 'static) {
        self.count += 1;
        let name = format!("entry{}", self.count);
        let action = gio::SimpleAction::new(&name, None);
        action.connect_activate(move |_, _| then());
        self.actions.add_action(&action);
        self.section.append(Some(label), Some(&format!("menu.{name}")));
    }

    /// What also has keys, which stand beside it.
    pub fn command(&mut self, label: &str, command: &str, is_on: bool, then: impl Fn() + 'static) {
        let action = gio::SimpleAction::new(command, None);
        action.set_enabled(is_on);
        action.connect_activate(move |_, _| then());
        self.actions.add_action(&action);
        let item = gio::MenuItem::new(Some(label), Some(&format!("menu.{command}")));
        item.set_attribute_value("accel", preferences::keys(command).map(|keys| keys.to_variant()).as_ref());
        self.section.append_item(&item);
        self.count += 1;
    }

    /// Room for a widget of this name.
    pub fn custom(&self, name: &str) {
        let item = gio::MenuItem::new(None, None);
        item.set_attribute_value("custom", Some(&name.to_variant()));
        self.section.append_item(&item);
    }

    pub fn line(&mut self) {
        self.section = gio::Menu::new();
        self.model.append_section(None, &self.section);
    }

    fn rating(&self, context: &Rc<Context>, album_id: &str, now: u8) {
        let action = gio::SimpleAction::new_stateful(
            "rating",
            Some(glib::VariantTy::INT32),
            &i32::from(now).to_variant(),
        );
        let (context, id) = (context.clone(), album_id.to_owned());
        action.connect_activate(move |_, stars| {
            let stars = stars.and_then(glib::Variant::get::<i32>).and_then(|stars| u8::try_from(stars).ok());
            stars.inspect(|&stars| context.client.rate(&id, stars, now));
        });
        self.actions.add_action(&action);
        let (stars, none) = (gio::Menu::new(), gio::Menu::new());
        for count in (1..=5).rev() {
            stars.append(Some(&"★".repeat(count)), Some(&format!("menu.rating({count})")));
        }
        none.append(Some("No Rating"), Some("menu.rating(0)"));
        let all = gio::Menu::new();
        all.append_section(None, &stars);
        all.append_section(None, &none);
        self.section.append_submenu(Some("_Rating"), &all);
    }

    pub fn model(&self) -> &gio::Menu {
        &self.model
    }

    /// Where the entries find what they do.
    pub fn serve(&self, widget: &impl IsA<gtk::Widget>) {
        widget.insert_action_group("menu", Some(&self.actions));
    }
}

/// Opens it at this place of the widget.
pub fn show(widget: &gtk::Widget, x: f64, y: f64, menu: &Menu) {
    let popover = gtk::PopoverMenu::from_model(Some(&menu.model));
    popover.set_parent(widget);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    menu.serve(&popover);
    // Once the chosen entry has done its work.
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}

/// Opens the menu of the page's own thing.
pub fn button(context: &Rc<Context>, what: impl Fn() -> Option<Thing> + 'static) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder()
        .icon_name("view-more-horizontal-symbolic")
        .tooltip_text("More Options")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let context = Rc::downgrade(context);
    button.set_create_popup_func(move |button| {
        let Some((context, thing)) = context.upgrade().zip(what()) else { return };
        let on = button.ancestor(Page::static_type()).and_downcast::<Page>();
        let menu = build(&context, &thing, None, on.as_ref());
        let popover = gtk::PopoverMenu::from_model(Some(menu.model()));
        menu.serve(&popover);
        button.set_popover(Some(&popover));
    });
    button
}

/// `on` is the page it stands on. The menu does not lead there.
fn build(context: &Rc<Context>, thing: &Thing, play: Option<Play>, on: Option<&Page>) -> Menu {
    let mut menu = Menu::default();
    let with = |then: fn(&Rc<Context>, &Thing)| {
        let (context, thing) = (context.clone(), thing.clone());
        move || then(&context, &thing)
    };
    match play {
        Some(play) => menu.entry("_Play", move || play()),
        None => {
            let start = thing.start(&context.state);
            if start == Start::Plays {
                menu.entry("_Pause", with(|context, _| context.press(Press::Pause)));
            } else {
                // Rating has the R.
                let words = start.words().replacen("Resume", "R_esume", 1).replacen("Play", "_Play", 1);
                menu.entry(&words, with(|context, thing| context.play(thing)));
            }
            if start != Start::Play {
                menu.entry("Play _from Start", with(|context, thing| context.play_from_start(thing)));
            }
        }
    }
    match thing {
        Thing::Artist(artist) => {
            // With one album they would say nothing.
            if artist.release_count > 1 {
                menu.entry(
                    "Play _Newest",
                    with(|context, thing| artist_load(context, thing, ArtistOrder::Newest, false)),
                );
                menu.entry(
                    "Play _Best Rated",
                    with(|context, thing| artist_load(context, thing, ArtistOrder::Best, false)),
                );
            }
            menu.entry(
                "_Shuffle",
                with(|context, thing| artist_load(context, thing, ArtistOrder::Discography, true)),
            );
        }
        Thing::Playlist(_) => menu.entry("_Shuffle", with(shuffle_playlist)),
        Thing::Album(_) | Thing::Song(_) => {}
    }
    enqueue_entries(&mut menu, context, thing);
    // Only the user's own can be deleted.
    if let Thing::Playlist(playlist) = thing
        && !playlist.read_only
    {
        menu.line();
        let (context, playlist) = (context.clone(), playlist.clone());
        menu.entry("_Delete Playlist…", move || {
            let (context, playlist) = (context.clone(), playlist.clone());
            // Once the menu is closed, or the keyboard would come back to it after the question and find it gone.
            glib::idle_add_local_once(move || context.ask_to_delete(&playlist));
        });
    }
    if let Thing::Album(album) = thing {
        menu.line();
        menu.rating(context, &album.id, context.state.rating(album));
    }
    let artist = ("Show _Artist", thing.artist_page());
    let pages = match thing {
        // A click on an artist, an album or a playlist opens its page.
        Thing::Artist(_) | Thing::Playlist(_) => vec![],
        Thing::Album(_) => vec![artist],
        Thing::Song(_) => vec![("Show A_lbum", thing.page()), artist],
    };
    let leads = |page: &Goto| on.is_none_or(|on| !on.shows(page));
    let pages: Vec<_> =
        pages.into_iter().filter_map(|(label, page)| Some((label, page.filter(leads)?))).collect();
    if !pages.is_empty() {
        menu.line();
    }
    for (label, page) in pages {
        let context = context.clone();
        menu.entry(label, move || context.open(&page));
    }
    menu
}

/// Play Next and Add to Queue.
pub fn enqueue_entries(menu: &mut Menu, context: &Rc<Context>, thing: &Thing) {
    if matches!(thing, Thing::Artist(_) | Thing::Playlist(_)) {
        menu.line();
    }
    for (label, next) in [("Play Ne_xt", true), ("Add to _Queue", false)] {
        let (context, thing) = (context.clone(), thing.clone());
        menu.entry(label, move || context.enqueue(&thing, next));
    }
}

pub fn artist_load(context: &Rc<Context>, artist: &Thing, order: ArtistOrder, shuffle: bool) {
    context.load(Load::Artist { id: artist.id().into(), order, shuffle }, 0, 0);
}

fn shuffle_playlist(context: &Rc<Context>, playlist: &Thing) {
    let (context, page) = (context.clone(), context.library().playlist(playlist.id()));
    glib::spawn_future_local(async move {
        match page.await {
            Ok(page) => context.shuffle(&page.songs, &page.playlist.name),
            Err(_) => context.say("Segno did not answer"),
        }
    });
}
