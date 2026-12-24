//! The Light page.

use relm4::adw;
use relm4::adw::prelude::*;

use super::{Ctx, group};
use crate::change::{Change, GLOW_MODES, MOTIONS};
use crate::widgets::{Range, choice_row, scale_row, string_row};

const fn px(max: f64) -> Range {
    Range {
        min: 0.0,
        max,
        step: 1.0,
        digits: 0,
    }
}

/// Rounds a slider value to a whole number in range.
pub(crate) fn whole(value: f64) -> u32 {
    value.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let glow = &ctx.snapshot.config.glow;

    let look = group("Effect");
    look.add(&effect_row(ctx));
    look.add(&choice_row(
        "Mode",
        &GLOW_MODES,
        glow.mode,
        ctx.emit(Change::GlowMode),
    ));
    look.add(&choice_row(
        "Motion",
        &MOTIONS,
        glow.motion,
        ctx.emit(Change::Motion),
    ));

    let shape = group("Shape");
    let thickness = Range {
        min: 1.0,
        ..px(64.0)
    };
    shape.add(&scale_row(
        "Thickness",
        &thickness,
        f64::from(glow.thickness),
        ctx.emit(|v| Change::Thickness(whole(v))),
    ));
    shape.add(&scale_row(
        "Spread",
        &px(256.0),
        f64::from(glow.spread),
        ctx.emit(|v| Change::Spread(whole(v))),
    ));
    let brightness = Range {
        min: 0.0,
        max: 2.0,
        step: 0.05,
        digits: 2,
    };
    shape.add(&scale_row(
        "Brightness",
        &brightness,
        glow.brightness,
        ctx.emit(|v: f64| Change::Brightness((v * 100.0).round() / 100.0)),
    ));
    shape.add(&scale_row(
        "Corner radius",
        &px(64.0),
        f64::from(glow.corner_radius),
        ctx.emit(|v| Change::CornerRadius(whole(v))),
    ));
    let decay = Range {
        min: 50.0,
        max: 2000.0,
        step: 10.0,
        digits: 0,
    };
    shape.add(&scale_row(
        "Beat decay in ms",
        &decay,
        f64::from(glow.beat_decay_ms),
        ctx.emit(|v| Change::BeatDecay(whole(v))),
    ));
    vec![look, shape]
}

fn effect_row(ctx: &Ctx<'_>) -> adw::ComboRow {
    let mut names = ctx.snapshot.effects.clone();
    let current = ctx.snapshot.config.effect.clone();
    if !names.contains(&current) {
        names.push(current.clone());
    }
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let selected = names
        .iter()
        .position(|name| *name == current)
        .and_then(|i| u32::try_from(i).ok())
        .unwrap_or(0);
    let row = string_row("Effect", &labels, selected);
    let emit = ctx.emit(Change::Effect);
    row.connect_selected_notify(move |row| {
        let index = usize::try_from(row.selected()).ok();
        if let Some(name) = index.and_then(|i| names.get(i)) {
            emit(name.clone());
        }
    });
    row
}
