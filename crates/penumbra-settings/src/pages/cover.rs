//! The Cover and lock page.

use relm4::adw;
use relm4::adw::prelude::*;

use super::{Ctx, group};
use crate::change::{COVER_STYLES, Change};
use crate::widgets::{choice_row, switch_row};

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let config = &ctx.snapshot.config;

    let cover = group("Cover viewer");
    cover.add(&choice_row(
        "Style",
        &COVER_STYLES,
        config.cover.style,
        ctx.emit(Change::CoverStyle),
    ));

    let lock = group("Lock screen");
    lock.add(&choice_row(
        "Style",
        &COVER_STYLES,
        config.lock.style,
        ctx.emit(Change::LockStyle),
    ));
    let clock = adw::EntryRow::builder()
        .title("Clock format")
        .text(config.lock.clock_format.as_str())
        .show_apply_button(true)
        .build();
    let emit = ctx.emit(Change::ClockFormat);
    clock.connect_apply(move |row| emit(row.text().to_string()));
    lock.add(&clock);
    lock.add(&switch_row(
        "Show controls",
        "Show play, pause and skip buttons on the lock screen.",
        config.lock.show_controls,
        ctx.emit(Change::ShowControls),
    ));
    vec![cover, lock]
}
