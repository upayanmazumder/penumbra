//! The server-side contract that the daemon implements.

use std::future::Future;
use std::time::Duration;

use penumbra_core::{Palette, PlaybackStatus, Rgb};

use crate::{EffectInfo, OutputInfo, PenumbraError, PluginInfo, TrackInfo};

/// The behavior behind `dev.upayan.Penumbra1`.
///
/// [`PenumbraInterface`](crate::PenumbraInterface) delegates every D-Bus method and property
/// to this trait. Arguments arrive parsed, so an implementation sees no D-Bus types.
pub trait PenumbraService: Send + Sync + 'static {
    /// `Reload()`: reads the config file again.
    fn reload(&self) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `SetPalette(s, s)`: overrides the palette.
    fn set_palette(
        &self,
        palette: Palette,
    ) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `ClearPalette()`: removes the override.
    fn clear_palette(&self) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `SetSetting(s key, s toml_value)`: sets one config value by its dotted key.
    fn set_setting(
        &self,
        key: String,
        toml_value: String,
    ) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `GetConfig() → s`: returns the effective config as TOML.
    fn get_config(&self) -> impl Future<Output = Result<String, PenumbraError>> + Send;

    /// `ListEffects() → a(ss)`.
    fn list_effects(&self) -> impl Future<Output = Result<Vec<EffectInfo>, PenumbraError>> + Send;

    /// `ListOutputs() → a(sb)`.
    fn list_outputs(&self) -> impl Future<Output = Result<Vec<OutputInfo>, PenumbraError>> + Send;

    /// `ListPlugins() → a(sss)`.
    fn list_plugins(&self) -> impl Future<Output = Result<Vec<PluginInfo>, PenumbraError>> + Send;

    /// `PlayPause()`.
    fn play_pause(&self) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `Next()`.
    fn next(&self) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `Previous()`.
    fn previous(&self) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `Seek(x offset_us)`: moves the position by a signed offset in microseconds.
    fn seek(&self, offset_us: i64) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `Flash(s color, u duration_ms)`: `None` means the palette.
    fn flash(
        &self,
        color: Option<Rgb>,
        duration: Duration,
    ) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// `ShowCover()`: spawns `penumbra-cover`.
    fn show_cover(&self) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// The `Enabled` property.
    fn enabled(&self) -> impl Future<Output = bool> + Send;

    /// Sets the `Enabled` property.
    fn set_enabled(&self, enabled: bool) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// The `Effect` property.
    fn effect(&self) -> impl Future<Output = String> + Send;

    /// Sets the `Effect` property. An unknown name returns `InvalidArgument`.
    fn set_effect(&self, effect: String) -> impl Future<Output = Result<(), PenumbraError>> + Send;

    /// The `Status` property.
    fn status(&self) -> impl Future<Output = PlaybackStatus> + Send;

    /// The `Track` property. `None` when no track plays.
    fn track(&self) -> impl Future<Output = Option<TrackInfo>> + Send;

    /// The `Palette` property.
    fn palette(&self) -> impl Future<Output = Palette> + Send;

    /// The `PaletteSource` property: `override`, `custom`, `plugin`, `album` or `fallback`.
    fn palette_source(&self) -> impl Future<Output = String> + Send;

    /// The `Suppressed` property.
    fn suppressed(&self) -> impl Future<Output = bool> + Send;

    /// The `ConfigError` property. Empty when the config is valid.
    fn config_error(&self) -> impl Future<Output = String> + Send;

    /// The `Version` property.
    fn version(&self) -> impl Future<Output = String> + Send;
}
