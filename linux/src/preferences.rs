//! Preferences, the shortcuts and Sign Out.

use gtk::glib;
use std::rc::Rc;

use adw::prelude::*;

use crate::{context::Context, settings::Values, state::About};

pub fn preferences(context: &Rc<Context>) {
    let switch = |title: &str, subtitle: &str, on: bool, set: fn(&mut Values, bool)| {
        let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).active(on).build();
        let context = context.clone();
        row.connect_active_notify(move |row| {
            context.settings.change(|values| set(values, row.is_active()));
            context.state.tell(About::Settings);
        });
        row
    };
    let (keeps, opens, groups) = {
        let values = context.settings.get();
        (values.keep_playing, values.opens_now_playing, values.group_by_type)
    };
    let playback = adw::PreferencesGroup::builder().title("Playback").build();
    playback.add(&switch(
        "Keep Playing When the Window Is Closed",
        "Closing minimizes the window while music plays on this computer",
        keeps,
        |values, on| values.keep_playing = on,
    ));
    playback.add(&switch(
        "Open Now Playing Automatically",
        "After a minute without input while music plays",
        opens,
        |values, on| values.opens_now_playing = on,
    ));
    let pages = adw::PreferencesGroup::builder().title("Artist Pages").build();
    pages.add(&switch(
        "Group by Type",
        "Albums, EPs, singles, live albums and so on under their own headings",
        groups,
        |values, on| values.group_by_type = on,
    ));
    let address = &context.account.address;
    let user = adw::ActionRow::builder()
        .title(&context.account.user_name)
        .subtitle(address.split_once("://").map_or(address.as_str(), |(_, host)| host))
        .use_markup(false)
        .build();
    user.add_prefix(&gtk::Image::from_icon_name("avatar-default-symbolic"));
    let out =
        gtk::Button::builder().label("_Sign Out").use_underline(true).valign(gtk::Align::Center).build();
    out.set_action_name(Some("app.sign-out"));
    user.add_suffix(&out);
    let account = adw::PreferencesGroup::builder().title("Account").build();
    account.add(&user);
    let page = adw::PreferencesPage::new();
    page.add(&playback);
    page.add(&pages);
    page.add(&account);
    let dialog = adw::PreferencesDialog::builder().content_width(560).build();
    dialog.add(&page);
    context.dialog(&dialog);
}

/// Asks first, because it takes a password to come back.
pub fn sign_out(context: &Rc<Context>, then: impl Fn() + 'static) {
    let dialog = adw::AlertDialog::builder()
        .heading("Sign Out?")
        .body("Music on this computer stops. You need your password to sign in again.")
        .default_response("cancel")
        .close_response("cancel")
        .build();
    dialog.add_responses(&[("cancel", "_Cancel"), ("out", "_Sign Out")]);
    dialog.set_response_appearance("out", adw::ResponseAppearance::Destructive);
    dialog.connect_response(Some("out"), move |_, _| then());
    context.dialog(&dialog);
}

/// Those of an action.
pub fn keys(action: &str) -> Option<&'static str> {
    let mut all = SHORTCUTS.iter().flat_map(|(_, keys)| *keys);
    all.find(|(of, ..)| *of == action).map(|(_, keys, _)| *keys)
}

/// Action, keys and what they do, by group. An empty action is a key that a list or a field knows by itself.
type Keys = (&'static str, &'static str, &'static str);
pub const SHORTCUTS: [(&str, &[Keys]); 4] = [
    (
        "Playback",
        &[
            ("play-pause", "<Control>space", "Play or Pause"),
            ("next", "<Control>Right", "Next Song"),
            ("previous", "<Control>Left", "Previous Song"),
            ("louder", "<Control>Up", "Louder"),
            ("quieter", "<Control>Down", "Quieter"),
            ("mute", "<Control>m", "Mute"),
            ("now-playing", "<Control>p", "Show or Close Now Playing"),
        ],
    ),
    (
        "Library",
        &[
            ("home", "<Alt>1", "Home"),
            ("artists", "<Alt>2", "Artists"),
            ("albums", "<Alt>3", "Albums"),
            ("search", "<Control>f", "Search"),
            ("back", "<Alt>Left", "Back"),
            ("", "Menu", "Menu of the Selected Item"),
        ],
    ),
    (
        "Queue",
        &[
            ("queue", "F9", "Show or Hide the Queue"),
            ("current-song", "<Control>l", "Go to the Current Song"),
            ("new-queue", "<Control>n", "New Queue"),
            ("save-queue", "<Control>s", "Save as Playlist"),
            ("", "Return", "Play the Selected Song"),
            ("", "Delete BackSpace", "Remove from Queue"),
        ],
    ),
    (
        "General",
        &[
            ("preferences", "<Control>comma", "Preferences"),
            ("shortcuts", "<Control>question", "Keyboard Shortcuts"),
            ("close", "<Control>w", "Close the Window"),
            ("quit", "<Control>q", "Quit"),
        ],
    ),
];

/// Keys that move the cursor in a text field.
pub fn is_for_text(key: &str) -> bool {
    matches!(key, "<Control>Left" | "<Control>Right" | "<Control>Up" | "<Control>Down")
}

/// An application's own keys come before the text field with the focus. These do not.
pub fn leave_keys_to_text(window: &impl IsA<gtk::Widget>, application: &adw::Application) {
    let keys = gtk::ShortcutController::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    for (action, key, _) in
        SHORTCUTS.iter().flat_map(|(_, keys)| *keys).filter(|(_, key, _)| is_for_text(key))
    {
        let application = application.clone();
        let then = gtk::CallbackAction::new(move |widget, _| {
            let focus = widget.root().and_then(|root| root.focus());
            if focus.is_some_and(|focus| focus.is::<gtk::Text>()) {
                return glib::Propagation::Proceed;
            }
            application.activate_action(action, None);
            glib::Propagation::Stop
        });
        keys.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(then)));
    }
    window.add_controller(keys);
}

pub fn shortcuts(over: &impl IsA<gtk::Widget>) {
    let dialog = adw::ShortcutsDialog::new();
    for (title, keys) in SHORTCUTS {
        let section = adw::ShortcutsSection::new(Some(title));
        for (_, key, words) in keys {
            section.add(adw::ShortcutsItem::new(words, key));
        }
        dialog.add(section);
    }
    dialog.present(Some(over));
}
