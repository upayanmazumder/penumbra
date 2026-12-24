//! `penumbra-settings`: the GTK settings app for penumbra.
//!
//! Each change calls `SetSetting` on `dev.upayan.Penumbra1` at once. The daemon applies and
//! persists it. See `docs/spec/config.md` and `docs/spec/dbus.md`.

mod app;
mod backend;
mod change;
mod pages;
mod widgets;
mod window;

/// The application ID.
const APP_ID: &str = "dev.upayan.Penumbra.Settings";

fn main() {
    let app = relm4::RelmApp::new(APP_ID);
    app.run::<app::App>(());
}
