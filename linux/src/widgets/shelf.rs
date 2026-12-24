//! A heading with ‹ › over pages of tiles. `AdwCarousel` shows one child per page and does not fill a page by width.

use std::{cell::RefCell, rc::Rc};

use gtk::prelude::*;

use super::{
    readout::Readout,
    tile::{Look, Tile},
    tiles::{Shape, Tiles},
};
use crate::{context::Context, thing::Thing};

pub struct Shelf {
    pub widget: gtk::Box,
    pub tiles: Tiles,
    context: Rc<Context>,
    look: Look,
    /// For covers without words.
    pub readout: Option<Rc<Readout>>,
    shown: RefCell<Vec<Tile>>,
}

impl Shelf {
    pub fn new(context: &Rc<Context>, title: &str, look: Look, shape: Shape) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.set_height_request(34);
        let label = gtk::Label::builder().label(title).xalign(0.0).css_classes(["title-4"]).build();
        label.set_accessible_role(gtk::AccessibleRole::Heading);
        head.append(&label);
        let readout = matches!(look, Look::Bare { .. }).then(Readout::new);
        match &readout {
            Some(readout) => {
                readout.label.set_margin_start(6);
                for label in [&label, &readout.label] {
                    label.set_valign(gtk::Align::BaselineCenter);
                }
                head.append(&readout.label);
            }
            None => label.set_hexpand(true),
        }
        let tiles = Tiles::new(shape);
        let [back, more] =
            [("go-previous-symbolic", "Back", -1), ("go-next-symbolic", "More", 1)].map(|(icon, tip, by)| {
                let button = gtk::Button::builder()
                    .icon_name(icon)
                    .tooltip_text(tip)
                    .valign(gtk::Align::Center)
                    .build();
                button.set_css_classes(&["circular", "pager"]);
                let turned = tiles.downgrade();
                button.connect_clicked(move |_| _ = turned.upgrade().map(|tiles| tiles.turn(by)));
                head.append(&button);
                button
            });
        tiles.connect_paged(move |page, pages| {
            for button in [&back, &more] {
                button.set_visible(pages > 1);
            }
            back.set_sensitive(page > 0);
            more.set_sensitive(page + 1 < pages);
        });
        widget.append(&head);
        widget.append(&tiles);
        widget.set_visible(false);
        Self { widget, tiles, context: context.clone(), look, readout, shown: RefCell::default() }
    }

    /// An empty shelf is not there. Tiles that stay the same are left alone.
    pub fn show(&self, things: &[Thing]) {
        let mut shown = self.shown.borrow_mut();
        while shown.len() > things.len() {
            shown.pop().inspect(|tile| tile.unparent());
        }
        while shown.len() < things.len() {
            let tile = Tile::new(&self.context, self.look);
            self.tiles.append(&tile);
            self.readout.iter().for_each(|readout| readout.follow(&tile));
            shown.push(tile);
        }
        for (tile, thing) in shown.iter().zip(things) {
            tile.set(thing);
        }
        self.readout.iter().for_each(|readout| readout.wait());
        self.widget.set_visible(!things.is_empty());
    }
}
