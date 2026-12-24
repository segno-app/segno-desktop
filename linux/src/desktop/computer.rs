//! What this computer tells Segno about itself (REQ-SES-05).

use std::{fs, path::Path};

use gtk::glib;
use segno_client::device::{Device, DeviceKind};

use crate::names;

pub fn device(install_id: &str) -> Device {
    Device {
        install_id: install_id.into(),
        name: name(),
        platform: "linux".into(),
        model: read("/sys/class/dmi/id/product_name"),
        app: "segno-linux".into(),
        app_name: "Segno for Linux".into(),
        app_version: names::VERSION.into(),
        kind: if has_battery() { DeviceKind::Laptop } else { DeviceKind::Desktop },
        player: true,
    }
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// The name in the desktop's settings, else the host name.
fn name() -> String {
    let pretty = read("/etc/machine-info").and_then(|text| {
        let line = text.lines().find_map(|line| line.strip_prefix("PRETTY_HOSTNAME="))?.to_owned();
        Some(line.trim_matches('"').to_owned()).filter(|name| !name.is_empty())
    });
    pretty.unwrap_or_else(|| glib::host_name().to_string())
}

/// Its own battery. That of a mouse has the scope `Device`.
fn has_battery() -> bool {
    let supplies = fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten();
    supplies.into_iter().any(|supply| {
        let value = |name: &str| read(supply.path().join(name));
        value("type").as_deref() == Some("Battery") && value("scope").as_deref() != Some("Device")
    })
}
