//! The large cover of a page is read ahead while the pointer rests where a click opens it (REQ-BRW-11).

use std::{cell::RefCell, rc::Rc, time::Duration};

use gtk::{glib, prelude::*};
use segno_client::api::Cover;

use crate::pictures::{Picture, Pictures};

/// The pointer rests so long before a click is likely.
const LIKELY: Duration = Duration::from_millis(80);

/// `cover` says whose page a click on `widget` opens.
pub fn read(
    widget: &impl IsA<gtk::Widget>,
    pictures: &Rc<Pictures>,
    cover: impl Fn() -> Option<Cover> + 'static,
) {
    let (pictures, cover) = (pictures.clone(), Rc::new(cover));
    let reading = Rc::new(RefCell::new(None::<glib::JoinHandle<()>>));
    let stop = |reading: &RefCell<Option<glib::JoinHandle<()>>>| {
        if let Some(before) = reading.take() {
            before.abort();
        }
    };
    let motion = gtk::EventControllerMotion::new();
    let begun = reading.clone();
    motion.connect_enter(move |_, _, _| {
        stop(&begun);
        let (pictures, cover) = (pictures.clone(), cover.clone());
        begun.replace(Some(glib::spawn_future_local(async move {
            glib::timeout_future(LIKELY).await;
            if let Some(cover) = cover() {
                _ = pictures.load(&cover, pictures.size_of(Picture::Page)).await;
            }
        })));
    });
    motion.connect_leave(move |_| stop(&reading));
    widget.add_controller(motion);
}
