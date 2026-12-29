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
