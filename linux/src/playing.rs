//! Where the sound is, as a glyph, a colour and words. Every view asks here (docs/design-guide.md, section 5).

use gtk::prelude::*;
use segno_client::api::{Kind, Writer};

/// What is said about the thing that plays, wherever it is shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Playing {
    Here { plays: bool },
    There { kind: Kind, device: String, plays: bool, online: bool },
}

impl Playing {
    /// The speaker always means this computer.
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Here { plays: true } => "audio-volume-high-symbolic",
            Self::Here { plays: false } => "segno-speaker-quiet-symbolic",
            Self::There { kind, .. } => device_icon(*kind),
        }
    }

    /// For a screen reader, and as a tooltip.
    pub fn words(&self) -> String {
        match self {
            Self::Here { plays: true } => "Playing".into(),
            Self::Here { plays: false } => "Paused".into(),
            Self::There { device, online: false, .. } => format!("Paused, {} is offline", named(device)),
            Self::There { device, plays: true, .. } => format!("Playing on {}", named(device)),
            Self::There { device, .. } => format!("Paused on {}", named(device)),
        }
    }

    /// Beside text. On a cover it is white.
    pub fn show_in(&self, image: &gtk::Image) {
        image.set_icon_name(Some(self.icon()));
        image.set_css_classes(&[if matches!(self, Self::Here { .. }) { "accent" } else { "dim-label" }]);
        image.update_property(&[gtk::accessible::Property::Label(&self.words())]);
    }
}

fn named(device: &str) -> &str {
    if device.is_empty() { "another device" } else { device }
}

/// The glyph and the name of a device that did something. Without a kind Segno does not know it any more, and what it
/// does not know is left out.
pub fn named_device<'a>(writer: &'a Writer, own_device: &str) -> Option<(&'static str, &'a str)> {
    let name = if writer.device_id == own_device { "This Computer" } else { &writer.device_name };
    Some((device_icon(writer.kind?), name))
}

pub fn device_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Phone => "phone-symbolic",
        Kind::Tablet => "tablet-symbolic",
        Kind::Laptop => "segno-laptop-symbolic",
        Kind::Desktop => "computer-symbolic",
        Kind::Car => "segno-car-symbolic",
        Kind::Web => "segno-web-symbolic",
        Kind::Other => "segno-speaker-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glyph_says_where_and_the_words_say_the_rest() {
        let there =
            |plays, online| Playing::There { kind: Kind::Phone, device: "Pixel 9".into(), plays, online };
        let cases = [
            (Playing::Here { plays: true }, "audio-volume-high-symbolic", "Playing"),
            (Playing::Here { plays: false }, "segno-speaker-quiet-symbolic", "Paused"),
            (there(true, true), "phone-symbolic", "Playing on Pixel 9"),
            (there(false, true), "phone-symbolic", "Paused on Pixel 9"),
            (there(false, false), "phone-symbolic", "Paused, Pixel 9 is offline"),
        ];
        for (playing, icon, words) in cases {
            assert_eq!((playing.icon(), playing.words().as_str()), (icon, words));
        }
    }
}
