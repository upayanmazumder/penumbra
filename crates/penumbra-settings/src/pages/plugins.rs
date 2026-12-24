//! The Plugins page.

use relm4::adw;
use relm4::adw::prelude::*;

use super::{Ctx, group};
use crate::change::Change;
use crate::widgets::switch_row;

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let plugins = &ctx.snapshot.config.plugins;

    let kinds = group("Plugin kinds");
    kinds.add(&switch_row(
        "Hooks",
        "Run scripts in the hooks folder on events.",
        plugins.hooks,
        ctx.emit(Change::Hooks),
    ));
    kinds.add(&switch_row(
        "Lua",
        "Run Lua plugins.",
        plugins.lua,
        ctx.emit(Change::Lua),
    ));
    kinds.add(&switch_row(
        "WASM",
        "Run WebAssembly plugins.",
        plugins.wasm,
        ctx.emit(Change::Wasm),
    ));

    let list = group("Installed plugins");
    for plugin in &ctx.snapshot.plugins {
        let subtitle = format!("{} · {}", plugin.kind, plugin.state);
        let row = adw::ActionRow::builder()
            .title(plugin.name.as_str())
            .subtitle(subtitle)
            .build();
        list.add(&row);
    }
    if ctx.snapshot.plugins.is_empty() {
        list.add(&adw::ActionRow::builder().title("No plugins found").build());
    }
    vec![kinds, list]
}
