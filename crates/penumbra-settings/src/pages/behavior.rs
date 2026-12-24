//! The Behavior page.

use std::cell::Cell;
use std::rc::Rc;

use penumbra_core::config::FlashColor;
use relm4::adw;
use relm4::adw::prelude::*;

use super::light::whole;
use super::{Ctx, group};
use crate::app::{AppMsg, ListKind};
use crate::change::Change;
use crate::widgets::{Range, color_row, list_group, scale_row, switch_row};

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let config = &ctx.snapshot.config;
    let behavior = &config.behavior;

    let hide = group("Hiding");
    hide.add(&switch_row(
        "Hide on fullscreen",
        "Hide the glow while a window is fullscreen.",
        behavior.hide_on_fullscreen,
        ctx.emit(Change::HideOnFullscreen),
    ));
    hide.add(&switch_row(
        "Hide on GameMode",
        "Hide the glow while GameMode runs.",
        behavior.hide_on_gamemode,
        ctx.emit(Change::HideOnGamemode),
    ));
    hide.add(&switch_row(
        "Keep awake while playing",
        "Stop the screen from idling while music plays.",
        config.keep_awake_while_playing,
        ctx.emit(Change::KeepAwake),
    ));
    let fade = Range {
        min: 0.0,
        max: 5000.0,
        step: 50.0,
        digits: 0,
    };
    hide.add(&scale_row(
        "Fade time in ms",
        &fade,
        f64::from(behavior.fade_ms),
        ctx.emit(|v| Change::FadeMs(whole(v))),
    ));

    vec![hide, flash_group(ctx), ignored_apps(ctx)]
}

fn flash_group(ctx: &Ctx<'_>) -> adw::PreferencesGroup {
    let notifications = &ctx.snapshot.config.notifications;
    let flash = group("Notifications");
    flash.add(&switch_row(
        "Flash on notifications",
        "Flash the glow when a notification arrives.",
        notifications.flash,
        ctx.emit(Change::NotificationFlash),
    ));

    let (use_palette, start) = match notifications.color {
        FlashColor::Palette => (true, ctx.snapshot.config.colors.fallback.primary),
        FlashColor::Custom(color) => (false, color),
    };
    let chosen = Rc::new(Cell::new(start));
    let custom = color_row("Flash color", start, {
        let chosen = Rc::clone(&chosen);
        let emit = ctx.emit(Change::NotificationColor);
        move |color| {
            chosen.set(color);
            emit(FlashColor::Custom(color));
        }
    });
    custom.set_sensitive(!use_palette);
    let palette_row = switch_row(
        "Use the palette color",
        "Flash with the current glow colors.",
        use_palette,
        {
            let custom = custom.clone();
            let emit = ctx.emit(Change::NotificationColor);
            move |on| {
                custom.set_sensitive(!on);
                emit(if on {
                    FlashColor::Palette
                } else {
                    FlashColor::Custom(chosen.get())
                });
            }
        },
    );
    flash.add(&palette_row);
    flash.add(&custom);
    flash
}

fn ignored_apps(ctx: &Ctx<'_>) -> adw::PreferencesGroup {
    list_group(
        "Ignored apps",
        "Notifications from these apps never flash the glow.",
        &ctx.snapshot.config.notifications.ignore_apps,
        ctx.send(|index| AppMsg::ListRemove(ListKind::IgnoreApps, index)),
        ctx.send(|item| AppMsg::ListAdd(ListKind::IgnoreApps, item)),
    )
}
