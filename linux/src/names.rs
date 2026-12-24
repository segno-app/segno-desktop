//! Everything that keeps a development build apart from the installed app (REQ-QLT-05).

use std::path::PathBuf;

use gtk::glib;

/// Only `scripts/install` and `scripts/package` build a release.
pub const DEVELOPMENT: bool = option_env!("SEGNO_APP_RELEASE").is_none();
pub const APP_ID: &str =
    if DEVELOPMENT { "io.github.segno_app.Segno.Devel" } else { "io.github.segno_app.Segno" };
pub const APP_NAME: &str = if DEVELOPMENT { "Segno (Development)" } else { "Segno" };
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// A development build has it too, from its resources.
pub const ICON: &str = "io.github.segno_app.Segno";
const FOLDER: &str = if DEVELOPMENT { "segno-desktop-devel" } else { "segno-desktop" };
/// Where a development build may always sign in to.
const THIS_COMPUTER: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

pub fn settings_folder() -> PathBuf {
    glib::user_config_dir().join(FOLDER)
}

pub fn data_folder() -> PathBuf {
    glib::user_data_dir().join(FOLDER)
}

pub fn cache_folder() -> PathBuf {
    glib::user_cache_dir().join(FOLDER)
}

/// A setting for tests, which the installed app does not have.
pub fn test_setting(name: &str) -> Option<String> {
    DEVELOPMENT.then(|| std::env::var(name).ok()).flatten()
}

/// `address` in the form the core gives it. A development build stays away from every server that is not named as a test
/// server: `SEGNO_APP_TEST_SERVERS` has the hosts, with commas between them.
pub fn may_sign_in(address: &str) -> bool {
    !DEVELOPMENT || is_test_server(address, &test_setting("SEGNO_APP_TEST_SERVERS").unwrap_or_default())
}

fn is_test_server(address: &str, named: &str) -> bool {
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = host.split('/').next().unwrap_or_default();
    let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
    !host.is_empty() && (THIS_COMPUTER.contains(&host) || named.split(',').any(|name| name.trim() == host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_development_build_signs_in_to_test_servers_only() {
        let named = "test-one, test-two";
        for good in
            ["http://test-one:7440", "https://test-two/path", "http://[::1]:80", "http://localhost:7440"]
        {
            assert!(is_test_server(good, named), "{good}");
        }
        for bad in [
            "http://music:7440",
            "http://test-one.example:1",
            "http://other/test-one",
            "http://test-one@music",
        ] {
            assert!(!is_test_server(bad, named), "{bad}");
        }
        assert!(!is_test_server("http://test-one:7440", ""), "nobody named it");
    }
}
