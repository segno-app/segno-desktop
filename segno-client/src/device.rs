//! What this computer tells Segno about itself on every request (§7.9.17).

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// RFC 3986: everything but the unreserved characters is encoded.
const VALUE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
/// Segno drops a longer value.
const MAX_BYTES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Laptop,
    Desktop,
}

/// The facts the app knows about itself and the computer. The app fills it in once, at the start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Made once per installation and kept. It is the device id at sign-in, or the start of it.
    pub install_id: String,
    /// The computer's own name, never the app's.
    pub name: String,
    pub platform: String,
    pub model: Option<String>,
    pub app: String,
    pub app_name: String,
    pub app_version: String,
    pub kind: DeviceKind,
    /// Whether it plays music, or is a remote only. Segno gives a remote no lease.
    pub player: bool,
}

impl Device {
    /// The value of the `Segno-Device` header. Always plain ASCII.
    pub fn header(&self) -> String {
        let kind = match self.kind {
            DeviceKind::Laptop => "laptop",
            DeviceKind::Desktop => "desktop",
        };
        let mut pairs = vec![("installId", self.install_id.as_str()), ("name", &self.name)];
        pairs.push(("platform", &self.platform));
        pairs.extend(self.model.as_deref().map(|model| ("model", model)));
        pairs.extend([("app", self.app.as_str()), ("appName", &self.app_name)]);
        pairs.extend([("appVersion", self.app_version.as_str()), ("kind", kind)]);
        // The last one, see `without_player`.
        pairs.push(("player", if self.player { "1" } else { "0" }));
        let pairs: Vec<String> = pairs
            .iter()
            .map(|(key, value)| format!("{key}={}", utf8_percent_encode(shorten(value), VALUE)))
            .collect();
        pairs.join("; ")
    }

    /// The header of the same device as a remote only.
    pub(crate) fn without_player(header: &str) -> String {
        format!("{}player=0", header.trim_end_matches("player=1").trim_end_matches("player=0"))
    }
}

/// Cuts at a character, so that a long computer name is shortened and not dropped.
fn shorten(value: &str) -> &str {
    &value[..value.floor_char_boundary(MAX_BYTES)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str) -> Device {
        Device {
            install_id: "6f1c2a0e-3b7d-4c55-9a1e-2f0b8d4c7e91".into(),
            name: name.into(),
            platform: "linux".into(),
            model: None,
            app: "segno-linux".into(),
            app_name: "Segno for Linux".into(),
            app_version: "0.1.0".into(),
            kind: DeviceKind::Desktop,
            player: true,
        }
    }

    #[test]
    fn header_encodes_every_value() {
        let expected = "installId=6f1c2a0e-3b7d-4c55-9a1e-2f0b8d4c7e91; name=Alice%E2%80%99s%3B%20PC; \
                        platform=linux; app=segno-linux; appName=Segno%20for%20Linux; appVersion=0.1.0; \
                        kind=desktop; player=1";
        assert_eq!(device("Alice’s; PC").header(), expected);
        let remote = Device { player: false, ..device("Alice’s; PC") }.header();
        assert_eq!([expected, &remote].map(Device::without_player), [remote.clone(), remote]);
    }

    #[test]
    fn long_name_is_cut_at_a_character() {
        let header = device(&"ü".repeat(100)).header();
        assert_eq!(header.matches("%C3%BC").count(), 64);
    }
}
