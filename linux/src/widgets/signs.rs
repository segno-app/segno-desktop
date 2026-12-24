//! How much of its box a sign fills. Every icon set has other margins, and on a cover a sign has the size that is
//! drawn (docs/design-guide.md, section 4).

use std::{cell::RefCell, collections::HashMap};

use gtk::{graphene, prelude::*};

use crate::theme::neutral;

/// The pixels an icon is looked at with.
const LOOK: usize = 64;

thread_local! {
    static KNOWN: RefCell<HashMap<String, graphene::Rect>> = RefCell::default();
}

pub fn icon(widget: &impl IsA<gtk::Widget>, name: &str, side: i32) -> gtk::IconPaintable {
    let flags = gtk::IconLookupFlags::FORCE_SYMBOLIC;
    let theme = gtk::IconTheme::for_display(&widget.display());
    theme.lookup_icon(name, &[], side, widget.scale_factor(), widget.direction(), flags)
}

/// The part of its box that is drawn, in parts of the side. All of it before the widget is on screen.
pub fn drawn(widget: &impl IsA<gtk::Widget>, name: &str) -> graphene::Rect {
    if let Some(known) = KNOWN.with_borrow(|known| known.get(name).copied()) {
        return known;
    }
    let Some(found) = look(widget, name) else { return graphene::Rect::new(0.0, 0.0, 1.0, 1.0) };
    KNOWN.with_borrow_mut(|known| known.insert(name.to_owned(), found));
    found
}

fn look(widget: &impl IsA<gtk::Widget>, name: &str) -> Option<graphene::Rect> {
    let snapshot = gtk::Snapshot::new();
    let side = LOOK as f64;
    icon(widget, name, LOOK as i32).snapshot_symbolic(&snapshot, side, side, &[neutral::white(1.0); 4]);
    let all = graphene::Rect::new(0.0, 0.0, LOOK as f32, LOOK as f32);
    let picture = widget.native()?.renderer()?.render_texture(snapshot.to_node()?, Some(&all));
    let mut pixels = vec![0; LOOK * LOOK * 4];
    picture.download(&mut pixels, LOOK * 4);
    let (left, top, right, bottom) = edges(&pixels)?;
    let part = |pixels: usize| pixels as f32 / LOOK as f32;
    Some(graphene::Rect::new(part(left), part(top), part(right - left), part(bottom - top)))
}

/// Where the pixels that are at least half covered begin and end.
fn edges(pixels: &[u8]) -> Option<(usize, usize, usize, usize)> {
    let covered =
        pixels.as_chunks::<4>().0.iter().enumerate().filter(|(_, pixel)| pixel.last() >= Some(&128));
    covered.map(|(at, _)| (at % LOOK, at / LOOK)).fold(None, |found, (x, y)| {
        let (left, top, right, bottom) = found.unwrap_or((x, y, x + 1, y + 1));
        Some((left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)))
    })
}

/// The side of the icon with which it is drawn so high.
pub fn side_for(widget: &impl IsA<gtk::Widget>, name: &str, high: f32) -> i32 {
    (high / drawn(widget, name).height()).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_drawn_counts() {
        let mut pixels = vec![0; LOOK * LOOK * 4];
        assert_eq!(edges(&pixels), None);
        for (x, y, alpha) in [(10, 20, 255), (30, 25, 128), (60, 60, 100)] {
            pixels[(y * LOOK + x) * 4 + 3] = alpha;
        }
        assert_eq!(edges(&pixels), Some((10, 20, 31, 26)));
    }
}
