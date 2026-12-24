//! The Players page.

use relm4::adw;

use super::Ctx;
use crate::app::{AppMsg, ListKind};
use crate::widgets::list_group;

pub(super) fn groups(ctx: &Ctx<'_>) -> Vec<adw::PreferencesGroup> {
    let players = &ctx.snapshot.config.players;
    vec![
        list_group(
            "Preferred players",
            "Globs on the bus name, in priority order, for example spotify.",
            &players.prefer,
            ctx.send(|index| AppMsg::ListRemove(ListKind::Prefer, index)),
            ctx.send(|item| AppMsg::ListAdd(ListKind::Prefer, item)),
        ),
        list_group(
            "Ignored players",
            "Globs on the bus name, for example firefox*.",
            &players.ignore,
            ctx.send(|index| AppMsg::ListRemove(ListKind::Ignore, index)),
            ctx.send(|item| AppMsg::ListAdd(ListKind::Ignore, item)),
        ),
    ]
}
