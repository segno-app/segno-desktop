//! The only code that applies a colour (REQ-COL-03 to 09; architecture §9.1). The core decides which one it is.

mod backdrop;

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

use adw::prelude::*;
use gtk::{gio, glib};
use segno_client::{
    api::{Glow, Palette, Rgb},
    colour::Colour,
};

pub use self::backdrop::Backdrop;
use crate::pictures::Pictures;

/// As long as the transitions in style.css.
const FADE: Duration = Duration::from_millis(300);
/// A cover that takes longer comes from Segno.
const AT_HAND: Duration = Duration::from_millis(40);

/// For what draws itself. All of them are neutral.
pub mod neutral {
    use gtk::gdk::RGBA;

    /// Around every cover.
    pub const HAIRLINE: RGBA = RGBA::new(1.0, 1.0, 1.0, 0.14);
    /// Where a cover is still missing.
    pub const PLATE: RGBA = RGBA::new(1.0, 1.0, 1.0, 0.06);
    /// Under a large cover.
    pub const SHADOW: RGBA = RGBA::new(0.0, 0.0, 0.0, 0.42);
    /// Of the marks on a cover.
    pub const GROUND: RGBA = RGBA::new(0.0, 0.0, 0.0, 0.78);
    pub const EDGE: RGBA = RGBA::new(1.0, 1.0, 1.0, 0.14);
    /// The ring of an unfinished album. The part that was heard has the colour of all signs.
    pub const TRACK: RGBA = RGBA::new(1.0, 1.0, 1.0, 0.20);
    /// The same round ▶, which has a lighter ground.
    pub const PLAY_TRACK: RGBA = RGBA::new(1.0, 1.0, 1.0, 0.30);
    pub const VALUE: RGBA = RGBA::new(1.0, 1.0, 1.0, 0.94);

    pub const fn white(alpha: f32) -> RGBA {
        RGBA::new(1.0, 1.0, 1.0, alpha)
    }

    pub const fn black(alpha: f32) -> RGBA {
        RGBA::new(0.0, 0.0, 0.0, alpha)
    }
}

/// The three accent colours of libadwaita.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Accent {
    fill: Rgb,
    on_fill: Rgb,
    text: Rgb,
}

impl Accent {
    fn of(palette: &Palette) -> Self {
        Self { fill: palette.raw, on_fill: palette.on_accent, text: palette.text }
    }

    fn css(self) -> String {
        let rgb = |Rgb(red, green, blue): Rgb| format!("rgb({red} {green} {blue})");
        format!(
            "window.segno, window.segno dialog, window.segno popover {{ --accent-bg-color: {}; --accent-fg-color: {}; \
             --accent-color: {}; }}",
            rgb(self.fill),
            rgb(self.on_fill),
            rgb(self.text)
        )
    }
}

pub struct Theme {
    accent: gtk::CssProvider,
    backdrop: Backdrop,
    window: gtk::Widget,
    shown: Cell<Option<Accent>>,
    wanted: RefCell<Option<Colour>>,
    /// Counts the colours, so that a late picture of an earlier one is dropped.
    count: Cell<u32>,
    /// Counts the fades: a colour may have two, the second with its cover.
    fades: Cell<u32>,
}

impl Theme {
    pub fn new(window: &impl IsA<gtk::Widget>, backdrop: &Backdrop) -> Rc<Self> {
        let style = adw::StyleManager::default();
        style.set_color_scheme(adw::ColorScheme::ForceDark);
        let display = gtk::prelude::WidgetExt::display(window);
        let base = gtk::CssProvider::new();
        base.connect_parsing_error(|_, section, error| {
            tracing::error!(place = %section.to_str(), %error, "style.css");
        });
        base.load_from_string(include_str!("style.css"));
        let accent = gtk::CssProvider::new();
        for (provider, more) in [(&base, 0), (&accent, 1)] {
            let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + more;
            gtk::style_context_add_provider_for_display(&display, provider, priority);
        }
        let theme = Rc::new(Self {
            accent,
            backdrop: backdrop.clone(),
            window: window.clone().upcast(),
            shown: Cell::default(),
            wanted: RefCell::default(),
            count: Cell::default(),
            fades: Cell::default(),
        });
        let changed = Rc::downgrade(&theme);
        style.connect_high_contrast_notify(move |_| _ = changed.upgrade().map(|theme| theme.contrast()));
        theme.contrast();
        theme
    }

    /// With high contrast the desktop's own colours apply, without a picture (REQ-COL-08).
    fn contrast(&self) {
        let own = !adw::StyleManager::default().is_high_contrast();
        self.backdrop.set_visible(own);
        if own {
            self.window.add_css_class("backdrop");
            self.shown.get().inspect(|accent| self.accent.load_from_string(&accent.css()));
        } else {
            self.window.remove_css_class("backdrop");
            self.accent.load_from_string("");
        }
    }

    /// Before anybody has signed in, Segno's fallback colour (REQ-COL-01), which it says to nobody else.
    pub fn show_brand(self: &Rc<Self>) {
        let backdrop = Glow { color: Rgb(0x3A, 0x7B, 0x82), strength: 1.0 };
        let (raw, text) = (Rgb(0x47, 0x94, 0x9C), Rgb(0x68, 0xBE, 0xC7));
        let palette = Palette { raw, text, on_accent: Rgb(255, 255, 255), backdrop };
        if self.wanted.borrow().as_ref().is_none_or(|wanted| wanted.palette != palette) {
            self.change(Colour { palette, cover: None }, None);
        }
    }

    /// Changes the picture and the controls (REQ-COL-05). The controls begin at once: that styles the whole window
    /// again, which would be seen as a jump once a cover is on its way to the new page. The picture has to be drawn
    /// first and follows a moment later. It does not wait for the cover, which comes into it when it is here.
    pub fn show(self: &Rc<Self>, colour: Colour, pictures: &Rc<Pictures>) {
        self.change(colour, Some(pictures.clone()));
    }

    fn change(self: &Rc<Self>, colour: Colour, pictures: Option<Rc<Pictures>>) {
        self.count.set(self.count.get() + 1);
        self.wanted.replace(Some(colour.clone()));
        let accent = Accent::of(&colour.palette);
        if self.shown.get() != Some(accent) {
            self.apply(accent);
        }
        let (theme, count) = (Rc::downgrade(self), self.count.get());
        glib::spawn_future_local(async move {
            let palette = colour.palette;
            let show = async |cover: Option<[[f32; 3]; 64]>| {
                let drawn = gio::spawn_blocking(move || backdrop::draw(cover.as_ref(), &palette)).await;
                let theme = theme.upgrade().filter(|theme| theme.count.get() == count);
                if let (Some(theme), Ok(drawn)) = (theme, drawn) {
                    theme.backdrop.next(drawn);
                    theme.fade();
                }
            };
            let (Some(cover), Some(pictures)) = (&colour.cover, pictures) else { return show(None).await };
            let mut few = std::pin::pin!(pictures.few_colours(cover));
            // One fade is calmer than two, when the cover is on this computer.
            if let Ok(few) = glib::future_with_timeout(AT_HAND, &mut few).await {
                return show(few).await;
            }
            show(None).await;
            if let Some(few) = few.await {
                show(Some(few)).await;
            }
        });
    }

    fn fade(self: &Rc<Self>) {
        let count = self.fades.get() + 1;
        self.fades.set(count);
        if count == 1 || !self.window.settings().is_gtk_enable_animations() {
            return self.backdrop.fade(1.0);
        }
        let (theme, began): (Weak<Self>, _) = (Rc::downgrade(self), Cell::new(None));
        self.backdrop.add_tick_callback(move |_, clock| {
            let Some(theme) = theme.upgrade().filter(|theme| theme.fades.get() == count) else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time();
            let since = now - began.get().unwrap_or(now);
            began.set(began.get().or(Some(now)));
            let part = (since as f64 / FADE.as_micros() as f64).min(1.0);
            let eased = part * part * (3.0 - 2.0 * part);
            theme.backdrop.fade(eased);
            if part < 1.0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    /// Once, not in steps: every change of it styles the whole window again, which takes longer than a frame. The
    /// controls fade by themselves, with the transitions in style.css.
    fn apply(&self, accent: Accent) {
        self.shown.set(Some(accent));
        if !adw::StyleManager::default().is_high_contrast() {
            self.accent.load_from_string(&accent.css());
        }
    }
}

/// The colours of a cover, 8 × 8, from its pixels in RGBA.
pub fn few_colours(picture: &image::RgbaImage) -> [[f32; 3]; 64] {
    let small = image::imageops::resize(picture, 8, 8, image::imageops::FilterType::Triangle);
    let mut colours = [[0.0; 3]; 64];
    for (colour, pixel) in colours.iter_mut().zip(small.pixels()) {
        *colour = [pixel[0], pixel[1], pixel[2]].map(f32::from);
    }
    colours
}
