//! Segno for Linux: a Segno client for GNOME.

mod app;
mod context;
mod desktop;
mod drag;
#[cfg(debug_assertions)]
mod driving;
mod idle;
mod menu;
mod names;
mod pages;
mod pictures;
mod player;
mod playing;
mod preferences;
mod queue;
mod settings;
mod shell;
mod state;
mod theme;
mod thing;
mod widgets;
mod window;
mod words;

use gtk::{gio, glib};
use tracing_subscriber::EnvFilter;

fn main() -> glib::ExitCode {
    desktop::graphics::choose_renderer();
    let filter = EnvFilter::try_from_env("SEGNO_APP_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    // With times, also in the journal: a report has to be matched with the log of the server.
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    if let Err(error) = gio::resources_register_include!("segno.gresource") {
        tracing::error!(%error, "The app's own icons are missing");
    }
    tracing::debug!("main");
    app::run()
}
