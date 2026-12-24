//! The Colors page.

use relm4::adw;
use relm4::adw::prelude::*;

use super::{Ctx, group};
use crate::app::{AppMsg, PaletteSlot};
use crate::change::{COLOR_SOURCES, Change};
use crate::widgets::{choice_row, color_row};

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let colors = &ctx.snapshot.config.colors;

    let source = group("Source");
    source.add(&choice_row(
        "Colors from",
        &COLOR_SOURCES,
        colors.source,
        ctx.emit(Change::ColorSource),
    ));

    let custom = group("Custom colors");
    custom.set_description(Some("The glow uses these when the source is Custom."));
    add_pair(ctx, &custom, PaletteSlot::Custom, colors.custom);

    let fallback = group("Fallback colors");
    fallback.set_description(Some("The glow uses these when no album art is available."));
    add_pair(ctx, &fallback, PaletteSlot::Fallback, colors.fallback);

    vec![source, custom, fallback]
}

fn add_pair(
    ctx: &Ctx<'_>,
    group: &adw::PreferencesGroup,
    slot: PaletteSlot,
    palette: penumbra_core::Palette,
) {
    group.add(&color_row(
        "Primary",
        palette.primary,
        ctx.send(move |color| AppMsg::PaletteColor {
            slot,
            secondary: false,
            color,
        }),
    ));
    group.add(&color_row(
        "Secondary",
        palette.secondary,
        ctx.send(move |color| AppMsg::PaletteColor {
            slot,
            secondary: true,
            color,
        }),
    ));
}
