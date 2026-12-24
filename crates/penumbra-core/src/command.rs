//! Commands that clients send to the daemon.

use std::time::Duration;

use crate::color::{Palette, Rgb};

/// A media player control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayerCommand {
    PlayPause,
    Next,
    Previous,
    /// Seeks by an offset in microseconds. A negative offset seeks back.
    Seek(i64),
}

/// A request to change daemon state.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    SetEnabled(bool),
    SetEffect(String),
    SetPalette(Palette),
    ClearPalette,
    /// Sets one config value by its dotted key, for example `glow.thickness`.
    SetSetting {
        key: String,
        value: toml::Value,
    },
    /// Flashes the glow. No color means the palette color.
    Flash {
        color: Option<Rgb>,
        duration: Duration,
    },
    Player(PlayerCommand),
    ShowCover,
    Reload,
}
