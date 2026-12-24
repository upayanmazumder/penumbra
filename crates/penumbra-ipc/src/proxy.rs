//! The client proxy.

use std::collections::HashMap;

use zbus::OwnedVariant;

use crate::PenumbraError;

/// The client side of `dev.upayan.Penumbra1`.
///
/// The macro generates [`Penumbra1Proxy`]. Methods return [`PenumbraError`], so a client can
/// match the error names of the spec.
#[zbus::proxy(
    interface = "dev.upayan.Penumbra1",
    default_service = "dev.upayan.Penumbra",
    default_path = "/dev/upayan/Penumbra"
)]
pub trait Penumbra1 {
    /// Reads the config file again.
    fn reload(&self) -> Result<(), PenumbraError>;

    /// Overrides the palette with two hex colors.
    fn set_palette(&self, primary: &str, secondary: &str) -> Result<(), PenumbraError>;

    /// Removes the palette override.
    fn clear_palette(&self) -> Result<(), PenumbraError>;

    /// Sets one config value by its dotted key. The value is TOML text.
    fn set_setting(&self, key: &str, toml_value: &str) -> Result<(), PenumbraError>;

    /// Returns the effective config as TOML.
    fn get_config(&self) -> Result<String, PenumbraError>;

    /// Returns each effect name with `builtin` or its file path.
    fn list_effects(&self) -> Result<Vec<(String, String)>, PenumbraError>;

    /// Returns each output connector and whether it shows a glow.
    fn list_outputs(&self) -> Result<Vec<(String, bool)>, PenumbraError>;

    /// Returns each plugin name, kind and state.
    fn list_plugins(&self) -> Result<Vec<(String, String, String)>, PenumbraError>;

    /// Toggles playback of the active player.
    fn play_pause(&self) -> Result<(), PenumbraError>;

    /// Skips to the next track.
    fn next(&self) -> Result<(), PenumbraError>;

    /// Goes back to the previous track.
    fn previous(&self) -> Result<(), PenumbraError>;

    /// Moves the position by a signed offset in microseconds.
    fn seek(&self, offset_us: i64) -> Result<(), PenumbraError>;

    /// Flashes the glow. An empty color means the palette.
    fn flash(&self, color: &str, duration_ms: u32) -> Result<(), PenumbraError>;

    /// Spawns `penumbra-cover`.
    fn show_cover(&self) -> Result<(), PenumbraError>;

    /// Whether the glow shows.
    #[zbus(property)]
    fn enabled(&self) -> zbus::Result<bool>;

    /// Shows or hides the glow.
    #[zbus(property)]
    fn set_enabled(&self, value: bool) -> zbus::Result<()>;

    /// The name of the active effect.
    #[zbus(property)]
    fn effect(&self) -> zbus::Result<String>;

    /// Switches the effect. An unknown name returns `InvalidArgument`.
    #[zbus(property)]
    fn set_effect(&self, value: &str) -> zbus::Result<()>;

    /// `Playing`, `Paused` or `Stopped`.
    #[zbus(property)]
    fn status(&self) -> zbus::Result<String>;

    /// The playing track. Empty when no track plays.
    #[zbus(property)]
    fn track(&self) -> zbus::Result<HashMap<String, OwnedVariant>>;

    /// The two palette colors in hex.
    #[zbus(property)]
    fn palette(&self) -> zbus::Result<(String, String)>;

    /// Where the palette comes from.
    #[zbus(property)]
    fn palette_source(&self) -> zbus::Result<String>;

    /// Whether a watcher hides the glow.
    #[zbus(property)]
    fn suppressed(&self) -> zbus::Result<bool>;

    /// The config error. Empty when the config is valid.
    #[zbus(property)]
    fn config_error(&self) -> zbus::Result<String>;

    /// The daemon version.
    #[zbus(property)]
    fn version(&self) -> zbus::Result<String>;

    /// The track changed. The Rust name avoids a clash with the `Track` property stream.
    #[zbus(signal, name = "TrackChanged")]
    fn track_changed_signal(&self, track: HashMap<String, OwnedVariant>) -> zbus::Result<()>;

    /// The playback status changed.
    #[zbus(signal)]
    fn playback_changed(&self, status: String) -> zbus::Result<()>;

    /// The palette changed. The Rust name avoids a clash with the `Palette` property stream.
    #[zbus(signal, name = "PaletteChanged")]
    fn palette_changed_signal(&self, primary: String, secondary: String) -> zbus::Result<()>;

    /// A beat happened.
    #[zbus(signal)]
    fn beat(&self, strength: f64) -> zbus::Result<()>;
}
