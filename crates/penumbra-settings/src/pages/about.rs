//! The About page.

use relm4::adw;
use relm4::adw::prelude::*;

use super::{Ctx, group};

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let about = group("penumbra");
    about.set_description(Some(
        "A glow on the screen edges that takes its colors from the album art.",
    ));
    let daemon = if ctx.snapshot.version.is_empty() {
        "Not running".to_owned()
    } else {
        ctx.snapshot.version.clone()
    };
    let config = penumbra_core::paths::config_file()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|err| err.to_string());
    for (title, value) in [
        ("Settings version", env!("CARGO_PKG_VERSION").to_owned()),
        ("Daemon version", daemon),
        ("Config file", config),
        ("License", "MIT or Apache-2.0".to_owned()),
        ("Source", env!("CARGO_PKG_REPOSITORY").to_owned()),
    ] {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(value)
            .subtitle_selectable(true)
            .build();
        row.add_css_class("property");
        about.add(&row);
    }
    vec![about]
}
