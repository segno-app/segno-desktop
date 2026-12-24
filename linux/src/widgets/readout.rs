//! The album's name beside the heading of its shelf on Home, for covers without words (design guide, section 4). A
//! tooltip would come late and lie over the covers.

use std::{cell::RefCell, rc::Rc};

use gtk::{glib, pango, prelude::*};

use super::{play::REST, tile::Tile};

pub struct Readout {
    pub label: gtk::Label,
    pointed: glib::WeakRef<Tile>,
    /// Has the keyboard, and shows it.
    focused: glib::WeakRef<Tile>,
    waiting: RefCell<Option<glib::SourceId>>,
}

impl Readout {
    pub fn new() -> Rc<Self> {
        let label = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["caption", "readout"])
            // The cover says it.
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        Rc::new(Self {
            label,
            pointed: glib::WeakRef::new(),
            focused: glib::WeakRef::new(),
            waiting: RefCell::default(),
        })
    }

    pub fn follow(self: &Rc<Self>, tile: &Tile) {
        let readout = Rc::downgrade(self);
        tile.connect_state_flags_changed(move |tile, before| {
            let Some(readout) = readout.upgrade() else { return };
            let now = tile.state_flags();
            for (flag, which) in [
                (gtk::StateFlags::PRELIGHT, &readout.pointed),
                (gtk::StateFlags::FOCUS_VISIBLE, &readout.focused),
            ] {
                if now.contains(flag) == before.contains(flag) {
                    continue;
                }
                if now.contains(flag) {
                    which.set(Some(tile));
                } else if which.upgrade().as_ref() == Some(tile) {
                    which.set(None);
                }
                if now.contains(gtk::StateFlags::FOCUS_VISIBLE) && flag == gtk::StateFlags::FOCUS_VISIBLE {
                    readout.stop();
                    readout.show(Some(tile));
                } else {
                    readout.wait();
                }
            }
        });
    }

    /// Something under the pointer has not changed for a while. That can be the album of the same tile too.
    pub fn wait(self: &Rc<Self>) {
        self.stop();
        let readout = Rc::downgrade(self);
        let shown = move || {
            let Some(readout) = readout.upgrade() else { return };
            readout.waiting.take();
            let tiles = [&readout.pointed, &readout.focused].map(glib::WeakRef::upgrade);
            readout.show(tiles.iter().flatten().find(|tile| tile.is_mapped()));
        };
        self.waiting.replace(Some(glib::timeout_add_local_once(REST, shown)));
    }

    fn stop(&self) {
        if let Some(waiting) = self.waiting.take() {
            waiting.remove();
        }
    }

    /// The words stay while the line fades out.
    fn show(&self, tile: Option<&Tile>) {
        let Some(thing) = tile.and_then(Tile::thing) else { return self.label.remove_css_class("shown") };
        self.label.set_label(&format!("{} · {}", thing.title(), thing.subtitle()));
        self.label.add_css_class("shown");
    }
}
