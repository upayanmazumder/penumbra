//! The server-side interface.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use penumbra_core::{Palette, PlaybackStatus, Rgb};
use zbus::object_server::{InterfaceRef, SignalEmitter};
use zbus::{Connection, OwnedVariant};

use crate::track::dict_of;
use crate::{BUS_NAME, INTERFACE_NAME, OBJECT_PATH, PenumbraError, PenumbraService, TrackInfo};

/// Serves a [`PenumbraService`] as `dev.upayan.Penumbra1`.
pub struct PenumbraInterface<S: PenumbraService> {
    service: Arc<S>,
}

impl<S: PenumbraService> PenumbraInterface<S> {
    /// Wraps a service.
    pub fn new(service: S) -> Self {
        Self::from_arc(Arc::new(service))
    }

    /// Wraps a shared service.
    pub fn from_arc(service: Arc<S>) -> Self {
        Self { service }
    }

    /// Returns the service.
    pub fn service(&self) -> &Arc<S> {
        &self.service
    }
}

fn parse_color(text: &str) -> Result<Rgb, PenumbraError> {
    text.parse().map_err(PenumbraError::invalid_argument)
}

fn track_error(err: zbus::Error) -> PenumbraError {
    PenumbraError::ZBus(err)
}

#[zbus::interface(name = "dev.upayan.Penumbra1")]
impl<S: PenumbraService> PenumbraInterface<S> {
    async fn reload(&self) -> Result<(), PenumbraError> {
        self.service.reload().await
    }

    async fn set_palette(&self, primary: String, secondary: String) -> Result<(), PenumbraError> {
        let palette = Palette::new(parse_color(&primary)?, parse_color(&secondary)?);
        self.service.set_palette(palette).await
    }

    async fn clear_palette(&self) -> Result<(), PenumbraError> {
        self.service.clear_palette().await
    }

    async fn set_setting(&self, key: String, toml_value: String) -> Result<(), PenumbraError> {
        self.service.set_setting(key, toml_value).await
    }

    async fn get_config(&self) -> Result<String, PenumbraError> {
        self.service.get_config().await
    }

    async fn list_effects(&self) -> Result<Vec<(String, String)>, PenumbraError> {
        let effects = self.service.list_effects().await?;
        Ok(effects.into_iter().map(|e| e.into_wire()).collect())
    }

    async fn list_outputs(&self) -> Result<Vec<(String, bool)>, PenumbraError> {
        let outputs = self.service.list_outputs().await?;
        Ok(outputs.into_iter().map(|o| (o.connector, o.lit)).collect())
    }

    async fn list_plugins(&self) -> Result<Vec<(String, String, String)>, PenumbraError> {
        let plugins = self.service.list_plugins().await?;
        Ok(plugins.into_iter().map(|p| p.into_wire()).collect())
    }

    async fn play_pause(&self) -> Result<(), PenumbraError> {
        self.service.play_pause().await
    }

    async fn next(&self) -> Result<(), PenumbraError> {
        self.service.next().await
    }

    async fn previous(&self) -> Result<(), PenumbraError> {
        self.service.previous().await
    }

    async fn seek(&self, offset_us: i64) -> Result<(), PenumbraError> {
        self.service.seek(offset_us).await
    }

    async fn flash(&self, color: String, duration_ms: u32) -> Result<(), PenumbraError> {
        let color = if color.is_empty() {
            None
        } else {
            Some(parse_color(&color)?)
        };
        let duration = Duration::from_millis(u64::from(duration_ms));
        self.service.flash(color, duration).await
    }

    async fn show_cover(&self) -> Result<(), PenumbraError> {
        self.service.show_cover().await
    }

    #[zbus(property)]
    async fn enabled(&self) -> bool {
        self.service.enabled().await
    }

    #[zbus(property)]
    async fn set_enabled(&self, value: bool) -> Result<(), PenumbraError> {
        self.service.set_enabled(value).await
    }

    #[zbus(property)]
    async fn effect(&self) -> String {
        self.service.effect().await
    }

    #[zbus(property)]
    async fn set_effect(&self, value: String) -> Result<(), PenumbraError> {
        self.service.set_effect(value).await
    }

    #[zbus(property)]
    async fn status(&self) -> String {
        self.service.status().await.as_str().to_owned()
    }

    #[zbus(property)]
    async fn track(&self) -> Result<HashMap<String, OwnedVariant>, PenumbraError> {
        dict_of(self.service.track().await.as_ref()).map_err(track_error)
    }

    #[zbus(property)]
    async fn palette(&self) -> (String, String) {
        let palette = self.service.palette().await;
        (palette.primary.to_string(), palette.secondary.to_string())
    }

    #[zbus(property)]
    async fn palette_source(&self) -> String {
        self.service.palette_source().await
    }

    #[zbus(property)]
    async fn suppressed(&self) -> bool {
        self.service.suppressed().await
    }

    #[zbus(property)]
    async fn config_error(&self) -> String {
        self.service.config_error().await
    }

    #[zbus(property)]
    async fn version(&self) -> String {
        self.service.version().await
    }

    #[zbus(signal, name = "TrackChanged")]
    async fn track_changed_signal(
        emitter: &SignalEmitter<'_>,
        track: HashMap<String, OwnedVariant>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn playback_changed(emitter: &SignalEmitter<'_>, status: String) -> zbus::Result<()>;

    #[zbus(signal, name = "PaletteChanged")]
    async fn palette_changed_signal(
        emitter: &SignalEmitter<'_>,
        primary: String,
        secondary: String,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn beat(emitter: &SignalEmitter<'_>, strength: f64) -> zbus::Result<()>;
}

/// Serves `service` at [`OBJECT_PATH`] and requests [`BUS_NAME`].
///
/// Returns the interface handle for signals and property changes.
pub async fn serve<S: PenumbraService>(
    connection: &Connection,
    service: S,
) -> zbus::Result<InterfaceRef<PenumbraInterface<S>>> {
    let server = connection.object_server();
    server
        .at(OBJECT_PATH, PenumbraInterface::new(service))
        .await?;
    connection.request_name(BUS_NAME).await?;
    server.interface(OBJECT_PATH).await
}

/// Emits `TrackChanged`. `None` sends the empty dict.
pub async fn emit_track_changed(
    emitter: &SignalEmitter<'_>,
    track: Option<&TrackInfo>,
) -> zbus::Result<()> {
    emitter
        .emit(INTERFACE_NAME, "TrackChanged", &dict_of(track)?)
        .await
}

/// Emits `PlaybackChanged`.
pub async fn emit_playback_changed(
    emitter: &SignalEmitter<'_>,
    status: PlaybackStatus,
) -> zbus::Result<()> {
    emitter
        .emit(INTERFACE_NAME, "PlaybackChanged", &status.as_str())
        .await
}

/// Emits `PaletteChanged`.
pub async fn emit_palette_changed(
    emitter: &SignalEmitter<'_>,
    palette: Palette,
) -> zbus::Result<()> {
    let body = (palette.primary.to_string(), palette.secondary.to_string());
    emitter.emit(INTERFACE_NAME, "PaletteChanged", &body).await
}

/// Emits `Beat`. The caller limits the rate with [`BeatThrottle`](crate::BeatThrottle).
pub async fn emit_beat(emitter: &SignalEmitter<'_>, strength: f64) -> zbus::Result<()> {
    emitter.emit(INTERFACE_NAME, "Beat", &strength).await
}

/// A property of `dev.upayan.Penumbra1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Property {
    Enabled,
    Effect,
    Status,
    Track,
    Palette,
    PaletteSource,
    Suppressed,
    ConfigError,
    Version,
}

/// Emits `PropertiesChanged` for a property that the daemon changed.
///
/// Setters through D-Bus emit the signal on their own.
pub async fn notify_property_changed<S: PenumbraService>(
    iface: &InterfaceRef<PenumbraInterface<S>>,
    property: Property,
) -> zbus::Result<()> {
    let emitter = iface.signal_emitter();
    let iface = iface.get().await;
    match property {
        Property::Enabled => iface.enabled_changed(emitter).await,
        Property::Effect => iface.effect_changed(emitter).await,
        Property::Status => iface.status_changed(emitter).await,
        Property::Track => iface.track_changed(emitter).await,
        Property::Palette => iface.palette_changed(emitter).await,
        Property::PaletteSource => iface.palette_source_changed(emitter).await,
        Property::Suppressed => iface.suppressed_changed(emitter).await,
        Property::ConfigError => iface.config_error_changed(emitter).await,
        Property::Version => iface.version_changed(emitter).await,
    }
}
