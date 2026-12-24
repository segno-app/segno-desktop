//! All albums, in one of five orders (REQ-BRW-03).

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use segno_client::library::{AlbumOrder, LocalClock};

use super::{Content, Frame, NARROW_SP, read_list};
use crate::{
    context::Context,
    settings::Order,
    thing::Thing,
    widgets::{
        grid::{Grid, Group, Style},
        sides::Sides,
        tile::Look,
        tiles::Shape,
    },
    words,
};

const ORDERS: [(Order, &str); 5] = [
    (Order::Added, "Recently Added"),
    (Order::Released, "Recent Releases"),
    (Order::BestNew, "Best New"),
    (Order::Played, "Recently Played"),
    (Order::Title, "Title"),
];

const COVERS: Style = Style {
    look: Look::Below { year: true },
    shape: Shape { target: 148, gap: 24, row_gap: 20, rows: 0, columns: 0 },
    narrow: Shape { target: 124, gap: 16, row_gap: 20, rows: 0, columns: 0 },
    above_heading: 0,
    below_heading: 6,
    top: 0,
};

pub struct Albums {
    context: Rc<Context>,
    widget: gtk::Box,
    frame: Frame,
    grid: Rc<Grid>,
    count: gtk::Label,
    /// The order in view is still the old one while the new one is read.
    in_view: Cell<Option<Order>>,
}

impl Albums {
    pub fn new(context: &Rc<Context>) -> Rc<Self> {
        let toggles = adw::ToggleGroup::new();
        for (_, name) in ORDERS {
            toggles.add(adw::Toggle::builder().name(name).label(name).build());
        }
        let names: Vec<_> = ORDERS.iter().map(|(_, name)| *name).collect();
        let drop_down = gtk::DropDown::from_strings(&names);
        drop_down.add_css_class("flat");
        let place =
            ORDERS.iter().position(|(order, _)| *order == context.settings.get().album_order).unwrap_or(0);
        toggles.set_active(place as u32);
        drop_down.set_selected(place as u32);
        toggles.bind_property("active", &drop_down, "selected").bidirectional().build();
        drop_down.set_visible(false);

        let count =
            gtk::Label::builder().hexpand(true).xalign(1.0).css_classes(["dim-label", "numeric"]).build();
        let top = gtk::Box::builder().margin_top(8).margin_bottom(12).build();
        top.append(&toggles);
        top.append(&drop_down);
        top.append(&count);
        let grid = Grid::new(context, COVERS);
        let frame = Frame::new(&grid.widget);
        frame.stack.set_vexpand(true);
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        // It has to be told how small it can get.
        let bar = adw::BreakpointBin::builder().width_request(100).height_request(1).build();
        bar.set_child(Some(&Sides::new(&top)));
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            NARROW_SP,
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&toggles, "visible", Some(&false.to_value()));
        narrow.add_setter(&drop_down, "visible", Some(&true.to_value()));
        bar.add_breakpoint(narrow);
        widget.append(&bar);
        widget.append(&frame.stack);

        let albums =
            Rc::new(Self { context: context.clone(), widget, frame, grid, count, in_view: Cell::default() });
        let chosen = Rc::downgrade(&albums);
        drop_down.connect_selected_notify(move |drop_down| {
            let Some(albums) = chosen.upgrade() else { return };
            let Some((order, _)) = ORDERS.get(drop_down.selected() as usize) else { return };
            albums.context.settings.change(|values| values.album_order = *order);
            albums.read();
        });
        albums
    }
}

impl Content for Albums {
    fn widget(&self) -> gtk::Widget {
        self.widget.clone().upcast()
    }

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn read(self: Rc<Self>) {
        let order = self.context.settings.get().album_order;
        let library = self.context.library().clone();
        let is_new = self.in_view.get() != Some(order) || !self.frame.has_content();
        read_list(
            &self,
            async {},
            is_new.then(|| library.albums_start(order.into())),
            move || library.albums(order.into()),
            move |page, albums, total| {
                #[cfg(debug_assertions)]
                let albums = crate::driving::many(albums);
                page.count.set_label(&total.map(words::albums).unwrap_or_default());
                if albums.is_empty() {
                    let (title, text) = match order {
                        Order::Played => ("Nothing Played Yet", "Albums you have played appear here."),
                        Order::BestNew => ("Nothing Here Yet", "New albums with good ratings appear here."),
                        _ => ("No Albums", "Add music to your Segno server and it appears here."),
                    };
                    return page.frame.say("segno-albums-symbolic", title, text);
                }
                let order_of = AlbumOrder::from(order);
                let clock = LocalClock::now(&words::zone_offset);
                let mut groups: Vec<Group> = Vec::new();
                for album in albums {
                    let heading = Some(words::heading(&order_of.heading(&album, &clock)));
                    match groups.last_mut().filter(|(last, _)| *last == heading) {
                        Some((_, things)) => things.push(Thing::Album(album)),
                        None => groups.push((heading, vec![Thing::Album(album)])),
                    }
                }
                page.grid.show(groups);
                if page.in_view.replace(Some(order)) != Some(order) {
                    page.grid.to_top();
                }
            },
        );
    }
}
