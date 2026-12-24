//! The Displays page.

use relm4::adw;
use relm4::adw::prelude::*;

use super::{Ctx, group};
use crate::app::AppMsg;
use crate::change::{Change, OUTPUT_MODES};
use crate::widgets::{choice_row, switch_row};

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let outputs = &ctx.snapshot.config.outputs;

    let mode = group("Mode");
    mode.add(&choice_row(
        "Show the glow on",
        &OUTPUT_MODES,
        outputs.mode,
        ctx.emit(Change::OutputMode),
    ));

    let list = group("Chosen displays");
    list.set_description(Some(
        "These switches apply when the mode is Chosen displays.",
    ));
    for (connector, subtitle) in rows(ctx) {
        let active = outputs.list.contains(&connector);
        let name = connector.clone();
        list.add(&switch_row(
            &connector,
            subtitle,
            active,
            ctx.send(move |on| AppMsg::Output {
                connector: name.clone(),
                on,
            }),
        ));
    }
    if ctx.snapshot.outputs.is_empty() && outputs.list.is_empty() {
        list.add(&adw::ActionRow::builder().title("No displays found").build());
    }
    vec![mode, list]
}

/// Lists the connected outputs, then chosen outputs that are not connected.
fn rows(ctx: &Ctx<'_>) -> Vec<(String, &'static str)> {
    let mut rows: Vec<(String, &'static str)> = ctx
        .snapshot
        .outputs
        .iter()
        .map(|output| {
            let subtitle = if output.lit { "Glowing" } else { "Dark" };
            (output.connector.clone(), subtitle)
        })
        .collect();
    for connector in &ctx.snapshot.config.outputs.list {
        if !rows.iter().any(|(name, _)| name == connector) {
            rows.push((connector.clone(), "Not connected"));
        }
    }
    rows
}
