//! The picture behind everything: the cover reduced to a few colours, Segno's backdrop colour as a glow, darker towards
//! the edges. No stock widget draws one.

use std::cell::{Cell, RefCell};

use adw::prelude::*;
use gtk::{gdk, glib, graphene, gsk, subclass::prelude::*};
use segno_client::api::{Palette, Rgb};

use super::neutral;

/// It is drawn at this size and stretched, which nobody sees in something so blurred.
const SIZE: (usize, usize) = (640, 400);
/// The colours are worked out at a fraction of that.
const COARSE: usize = 8;
const BASE: [f32; 3] = [9.0, 11.0, 13.0];

/// How strong each layer is. Quiet, so that the covers stand out.
const COVER: f32 = 0.15;
const WIDE: f32 = 0.34;
const NARROW: f32 = 0.26;
const VIGNETTE: f32 = 0.48;
const DARK: f32 = 0.72;

/// As high as the player bar, where it is black, and over how much above that it gets there.
const FLOOR: f32 = 72.0;
const RISE: f32 = 320.0;
const FLOOR_MS: u32 = 220;

/// Takes some milliseconds, so never on the main thread. `cover` is a picture in RGB of 8 × 8.
pub fn draw(cover: Option<&[[f32; 3]; 64]>, palette: &Palette) -> gdk::Texture {
    let coarse = coarse(cover.map(blurred).as_deref(), palette);
    let (width, height) = SIZE;
    let mut noise = 1_u32;
    let mut bytes = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let colour = sample(&coarse, x as f32 / COARSE as f32 - 0.5, y as f32 / COARSE as f32 - 0.5);
            for value in colour {
                // Without a little noise, such dark gradients show steps.
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                bytes.push((value + (noise >> 24) as f32 / 256.0) as u8);
            }
        }
    }
    let bytes = glib::Bytes::from_owned(bytes);
    gdk::MemoryTexture::new(width as i32, height as i32, gdk::MemoryFormat::R8g8b8, &bytes, width * 3)
        .upcast()
}

const COLUMNS: usize = SIZE.0 / COARSE;
const ROWS: usize = SIZE.1 / COARSE;

/// The colour at a place between the coarse points.
fn sample(points: &[[f32; 3]], x: f32, y: f32) -> [f32; 3] {
    let (x, y) = (x.clamp(0.0, COLUMNS as f32 - 1.0), y.clamp(0.0, ROWS as f32 - 1.0));
    let (left, top) = (x as usize, y as usize);
    let (right, bottom) = ((left + 1).min(COLUMNS - 1), (top + 1).min(ROWS - 1));
    let (part_x, part_y) = (smooth(x.fract()), smooth(y.fract()));
    let row = |y: usize| mix(points[y * COLUMNS + left], points[y * COLUMNS + right], part_x);
    mix(row(top), row(bottom), part_y)
}

fn smooth(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

/// The cover's few colours over the whole picture, cropped to its shape.
fn blurred(cover: &[[f32; 3]; 64]) -> Vec<[f32; 3]> {
    let points = (0..ROWS).flat_map(|y| (0..COLUMNS).map(move |x| (x, y)));
    points
        .map(|(x, y)| {
            // A square a fifth larger than the longer side, in the middle.
            let place = |at: usize, count: usize| {
                ((at as f32 + 0.5 - count as f32 / 2.0) / (COLUMNS as f32 * 1.2) + 0.5) * 8.0
            };
            let (x, y) = (place(x, COLUMNS), place(y, ROWS));
            let (mut sum, mut weights) = ([0.0; 3], 0.0);
            for (index, colour) in cover.iter().enumerate() {
                let (dx, dy) = ((index % 8) as f32 + 0.5 - x, (index / 8) as f32 + 0.5 - y);
                let weight = (-(dx * dx + dy * dy) / 1.1).exp();
                weights += weight;
                (0..3).for_each(|part| sum[part] += colour[part] * weight);
            }
            let colour = sum.map(|part| part / weights);
            let grey = colour.iter().sum::<f32>() / 3.0;
            colour.map(|part| grey + (part - grey) * 0.78)
        })
        .collect()
}

/// The glows, edges and darkening have the shapes of Segno for Windows. Places and radii are parts of width and height.
fn coarse(art: Option<&[[f32; 3]]>, palette: &Palette) -> Vec<[f32; 3]> {
    let glow = parts(palette.backdrop.color);
    let strength = (palette.backdrop.strength as f32).clamp(0.0, 1.0);
    let points = (0..ROWS).flat_map(|y| (0..COLUMNS).map(move |x| (x, y)));
    points
        .enumerate()
        .map(|(index, (x, y))| {
            let (x, y) = ((x as f32 + 0.5) / COLUMNS as f32, (y as f32 + 0.5) / ROWS as f32);
            let from =
                |across: f32, down: f32, wide: f32, high: f32| ((x - across) / wide).hypot((y - down) / high);
            let mut colour = BASE;
            if let Some(art) = art {
                colour = mix(colour, art[index], COVER);
            }
            let wide = ramp(from(0.34, 0.46, 0.46, 0.74), &[(0.0, WIDE), (1.0, 0.0)]);
            colour = mix(colour, glow, wide * strength);
            let core = ramp(from(0.34, 0.36, 0.32, 0.52), &[(0.0, NARROW), (0.48, 0.08), (1.0, 0.0)]);
            colour = mix(colour, glow, core * strength);
            let edge = ramp(from(0.5, 0.43, 0.71, 0.81), &[(0.24, 0.0), (0.78, VIGNETTE)]);
            colour = mix(colour, [0.0; 3], edge);
            let across = (x + y) / 2.0;
            let dark = ramp(across, &[(0.0, 0.18), (0.5, 0.48), (1.0, DARK)]);
            let tint = ramp(across, &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]);
            mix(colour, [6.0, 8.0, 10.0].map(|part| part * tint), dark)
        })
        .collect()
}

pub fn parts(Rgb(red, green, blue): Rgb) -> [f32; 3] {
    [red, green, blue].map(f32::from)
}

fn mix(from: [f32; 3], to: [f32; 3], part: f32) -> [f32; 3] {
    std::array::from_fn(|index| from[index] + (to[index] - from[index]) * part)
}

/// The value at `at` between stops, which are in order.
fn ramp(at: f32, stops: &[(f32, f32)]) -> f32 {
    let mut before = stops[0];
    for &stop in stops {
        if at < stop.0 {
            let part = if stop.0 > before.0 { (at - before.0) / (stop.0 - before.0) } else { 1.0 };
            return before.1 + (stop.1 - before.1) * part.max(0.0);
        }
        before = stop;
    }
    before.1
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Backdrop {
        /// How black it is where the player bar stands, from 0 to 1.
        pub floor: Cell<f64>,
        pub sinking: RefCell<Option<adw::TimedAnimation>>,
        pub old: RefCell<Option<gdk::Texture>>,
        pub new: RefCell<Option<gdk::Texture>>,
        /// How far the fade from old to new is, from 0 to 1.
        pub part: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Backdrop {
        const NAME: &'static str = "SegnoBackdrop";
        type Type = super::Backdrop;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Backdrop {}

    impl WidgetImpl for Backdrop {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let area = graphene::Rect::new(0.0, 0.0, self.obj().width() as f32, self.obj().height() as f32);
            let draw = |picture: &gdk::Texture| {
                snapshot.append_scaled_texture(picture, gsk::ScalingFilter::Linear, &area);
            };
            match (&*self.old.borrow(), &*self.new.borrow()) {
                (Some(old), Some(new)) if self.part.get() < 1.0 => {
                    snapshot.push_cross_fade(self.part.get());
                    draw(old);
                    snapshot.pop();
                    draw(new);
                    snapshot.pop();
                }
                (_, Some(new)) => draw(new),
                _ => {}
            }
            // To black at the bottom, so that the player bar is a part of it and needs no ground of its own.
            let deep = self.floor.get() as f32;
            if deep <= 0.0 {
                return;
            }
            let (floor, width) = (area.height() - FLOOR, area.width());
            let point = |y| graphene::Point::new(0.0, y);
            let stop = |at, alpha| gsk::ColorStop::new(at, neutral::black(alpha * deep));
            // Without an edge at either end.
            let stops = [stop(0.0, 0.0), stop(0.25, 0.16), stop(0.5, 0.5), stop(0.75, 0.84), stop(1.0, 1.0)];
            let rise = graphene::Rect::new(0.0, floor - RISE, width, RISE);
            snapshot.append_linear_gradient(&rise, &point(floor - RISE), &point(floor), &stops);
            snapshot.append_color(&neutral::black(deep), &graphene::Rect::new(0.0, floor, width, FLOOR));
        }
    }
}

glib::wrapper! {
    pub struct Backdrop(ObjectSubclass<imp::Backdrop>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Backdrop {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Backdrop {
    /// Begins a fade to this one.
    pub fn next(&self, picture: gdk::Texture) {
        let imp = self.imp();
        let new = imp.new.replace(Some(picture));
        // From what is seen now, which in the middle of a fade is neither of the two.
        let seen = match (imp.old.take(), &new) {
            (Some(old), Some(new)) if imp.part.get() < 1.0 => Some(between(&old, new, imp.part.get())),
            _ => new,
        };
        imp.old.replace(seen);
        self.fade(0.0);
    }

    /// Whether the player bar stands on it.
    pub fn set_floor(&self, there: bool) {
        let imp = self.imp();
        let to = if there { 1.0 } else { 0.0 };
        let weak = self.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |deep| {
            if let Some(backdrop) = weak.upgrade() {
                backdrop.imp().floor.set(deep);
                backdrop.queue_draw();
            }
        });
        let sinking = adw::TimedAnimation::new(self, imp.floor.get(), to, FLOOR_MS, target);
        // Without animations in the desktop's settings it is there at once.
        sinking.play();
        if let Some(before) = imp.sinking.replace(Some(sinking)) {
            before.pause();
        }
    }

    pub fn fade(&self, part: f64) {
        self.imp().part.set(part);
        if part >= 1.0 {
            self.imp().old.take();
        }
        self.queue_draw();
    }
}

fn between(old: &gdk::Texture, new: &gdk::Texture, part: f64) -> gdk::Texture {
    let line = new.width() as usize * 3;
    let bytes = |texture: &gdk::Texture| {
        let mut loader = gdk::TextureDownloader::new(texture);
        loader.set_format(gdk::MemoryFormat::R8g8b8);
        loader.download_bytes()
    };
    let ((old, step), (own, own_step)) = (bytes(old), bytes(new));
    let part = (part * 256.0) as i32;
    let rows = old.chunks(step).zip(own.chunks(own_step));
    let mixed: Vec<u8> = rows
        .flat_map(|(old, own)| old[..line].iter().zip(&own[..line]))
        .map(|(&old, &own)| (i32::from(old) + (i32::from(own) - i32::from(old)) * part / 256) as u8)
        .collect();
    let bytes = glib::Bytes::from_owned(mixed);
    gdk::MemoryTexture::new(new.width(), new.height(), gdk::MemoryFormat::R8g8b8, &bytes, line).upcast()
}

#[cfg(test)]
mod tests {
    use segno_client::api::Glow;

    use super::*;

    #[test]
    fn the_glow_has_the_shape_of_windows() {
        let colour = Rgb(0xAA, 0x7B, 0x53);
        let palette = Palette {
            raw: colour,
            text: colour,
            on_accent: colour,
            backdrop: Glow { color: colour, strength: 1.0 },
        };
        let drawn = coarse(None, &palette);
        // Worked out apart from this code.
        for (x, y, expected) in [
            (0, 0, [5.1, 5.5, 6.1]),
            (27, 18, [53.5, 41.1, 30.8]),
            (40, 25, [29.4, 24.7, 21.0]),
            (60, 10, [7.4, 8.9, 10.5]),
            (79, 49, [1.4, 1.7, 2.0]),
        ] {
            let found = drawn[y * COLUMNS + x];
            assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1.0), "{x} {y}: {found:?}");
        }
    }

    #[test]
    fn a_ramp_runs_between_its_stops() {
        let stops = [(10.0, 1.0), (20.0, 0.0)];
        for (at, expected) in [(0.0, 1.0), (10.0, 1.0), (15.0, 0.5), (20.0, 0.0), (90.0, 0.0)] {
            assert!((ramp(at, &stops) - expected).abs() < 1e-6, "{at}");
        }
    }
}
