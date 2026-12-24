//! What the app remembers between two starts. The token is not here: see `desktop::secrets`.

use std::{
    cell::{Ref, RefCell},
    rc::Rc,
};

use segno_client::{files::Kept, library::AlbumOrder};
use serde::{Deserialize, Serialize};

use crate::names;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Values {
    /// Made once per installation (§7.9.17).
    pub install_id: String,
    pub account: Option<Account>,
    /// For the next sign-in.
    pub last_address: String,
    pub last_user: String,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
    pub queue_shown: bool,
    pub album_order: Order,
    /// Of an artist's discography.
    pub newest_first: bool,
    /// Albums, EPs and so on of an artist under headings of their own.
    pub group_by_type: bool,
    /// The row with the facts about an album or artist, on all their pages.
    pub facts_open: bool,
    pub keep_playing: bool,
    pub opens_now_playing: bool,
}

/// Who is signed in, and where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub address: String,
    pub server_id: String,
    pub server_name: String,
    pub user_id: String,
    pub user_name: String,
    /// This computer in Segno's device lists.
    #[serde(default)]
    pub device_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Order {
    #[default]
    Added,
    Released,
    BestNew,
    Played,
    Title,
}

impl From<Order> for AlbumOrder {
    fn from(order: Order) -> Self {
        match order {
            Order::Added => Self::Added,
            Order::Released => Self::Released,
            Order::BestNew => Self::BestNew,
            Order::Played => Self::Played,
            Order::Title => Self::Title,
        }
    }
}

impl Default for Values {
    fn default() -> Self {
        Self {
            install_id: String::new(),
            account: None,
            last_address: String::new(),
            last_user: String::new(),
            width: 1280,
            height: 800,
            maximized: false,
            queue_shown: true,
            album_order: Order::Added,
            newest_first: false,
            group_by_type: true,
            facts_open: true,
            keep_playing: true,
            opens_now_playing: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Settings(Rc<RefCell<Kept<Values>>>);

impl Settings {
    pub fn open() -> Self {
        let settings =
            Self(Rc::new(RefCell::new(Kept::open(names::settings_folder().join("settings.json")))));
        if settings.get().install_id.is_empty() {
            settings.change(|values| values.install_id = uuid::Uuid::new_v4().to_string());
        }
        settings
    }

    pub fn get(&self) -> Ref<'_, Values> {
        Ref::map(self.0.borrow(), |kept| &kept.value)
    }

    pub fn change(&self, change: impl FnOnce(&mut Values)) {
        let mut kept = self.0.borrow_mut();
        let before = kept.value.clone();
        change(&mut kept.value);
        if kept.value != before {
            kept.save();
        }
    }
}
