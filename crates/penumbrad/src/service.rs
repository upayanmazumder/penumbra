use std::sync::Arc;
use std::time::Duration;

use penumbra_core::config::Config;
use penumbra_core::{Palette, PlaybackStatus, PlayerCommand, Rgb};
use penumbra_ipc::{
    EffectInfo, OutputInfo, PenumbraError, PenumbraService, PluginInfo, Property, TrackInfo,
};
use penumbra_media::{MediaError, MediaHandle};
use tokio::sync::{RwLock, mpsc, oneshot};

use crate::transition::PaletteSource;

pub(crate) enum Action {
    Reload,
    Setting {
        key: String,
        text: String,
        auto_property: Option<Property>,
    },
    Palette(Option<Palette>),
    Flash(Option<Rgb>, Duration),
}

pub(crate) type Response = oneshot::Sender<Result<(), PenumbraError>>;
pub(crate) type Requests = mpsc::Receiver<(Action, Response)>;

pub(crate) struct View {
    pub config: Config,
    pub config_error: String,
    pub status: PlaybackStatus,
    pub track: Option<TrackInfo>,
    pub palette: Palette,
    pub palette_source: PaletteSource,
    pub outputs: Vec<OutputInfo>,
    pub effects: Vec<EffectInfo>,
    pub media: Option<MediaHandle>,
}

pub(crate) struct Service {
    view: Arc<RwLock<View>>,
    actions: mpsc::Sender<(Action, Response)>,
}

impl Service {
    pub(crate) fn new(view: Arc<RwLock<View>>) -> (Self, Requests) {
        let (actions, requested) = mpsc::channel(16);
        (Self { view, actions }, requested)
    }

    async fn action(&self, action: Action) -> Result<(), PenumbraError> {
        let (reply, response) = oneshot::channel();
        self.actions.send((action, reply)).await.map_err(failed)?;
        response.await.map_err(failed)?
    }

    async fn command(&self, command: PlayerCommand) -> Result<(), PenumbraError> {
        let media = self.view.read().await.media.clone();
        let Some(media) = media else {
            return Err(PenumbraError::no_player("no player is active"));
        };
        media.command(command).await.map_err(|error| match error {
            MediaError::NoPlayer => PenumbraError::no_player(error),
            MediaError::DBus(error) => PenumbraError::ZBus(error),
            error => failed(error),
        })
    }

    async fn setting(
        &self,
        key: String,
        text: String,
        auto_property: Option<Property>,
    ) -> Result<(), PenumbraError> {
        self.action(Action::Setting {
            key,
            text,
            auto_property,
        })
        .await
    }
}

fn failed(error: impl std::fmt::Display) -> PenumbraError {
    PenumbraError::ZBus(zbus::Error::Failure(error.to_string()))
}

impl PenumbraService for Service {
    async fn reload(&self) -> Result<(), PenumbraError> {
        self.action(Action::Reload).await
    }

    async fn set_palette(&self, palette: Palette) -> Result<(), PenumbraError> {
        self.action(Action::Palette(Some(palette))).await
    }

    async fn clear_palette(&self) -> Result<(), PenumbraError> {
        self.action(Action::Palette(None)).await
    }

    async fn set_setting(&self, key: String, toml_value: String) -> Result<(), PenumbraError> {
        self.setting(key, toml_value, None).await
    }

    async fn get_config(&self) -> Result<String, PenumbraError> {
        Ok(self.view.read().await.config.to_toml_string())
    }

    async fn list_effects(&self) -> Result<Vec<EffectInfo>, PenumbraError> {
        Ok(self.view.read().await.effects.clone())
    }

    async fn list_outputs(&self) -> Result<Vec<OutputInfo>, PenumbraError> {
        Ok(self.view.read().await.outputs.clone())
    }

    async fn list_plugins(&self) -> Result<Vec<PluginInfo>, PenumbraError> {
        Ok(Vec::new())
    }

    async fn play_pause(&self) -> Result<(), PenumbraError> {
        self.command(PlayerCommand::PlayPause).await
    }

    async fn next(&self) -> Result<(), PenumbraError> {
        self.command(PlayerCommand::Next).await
    }

    async fn previous(&self) -> Result<(), PenumbraError> {
        self.command(PlayerCommand::Previous).await
    }

    async fn seek(&self, offset_us: i64) -> Result<(), PenumbraError> {
        self.command(PlayerCommand::Seek(offset_us)).await
    }

    async fn flash(&self, color: Option<Rgb>, duration: Duration) -> Result<(), PenumbraError> {
        self.action(Action::Flash(color, duration)).await
    }

    async fn show_cover(&self) -> Result<(), PenumbraError> {
        let mut child = tokio::process::Command::new("penumbra-cover")
            .spawn()
            .map_err(failed)?;
        tokio::spawn(async move {
            if let Err(error) = child.wait().await {
                tracing::warn!(%error, "could not wait for penumbra-cover");
            }
        });
        Ok(())
    }

    async fn enabled(&self) -> bool {
        self.view.read().await.config.enabled
    }

    async fn set_enabled(&self, enabled: bool) -> Result<(), PenumbraError> {
        self.setting(
            "enabled".to_owned(),
            enabled.to_string(),
            Some(Property::Enabled),
        )
        .await
    }

    async fn effect(&self) -> String {
        self.view.read().await.config.effect.clone()
    }

    async fn set_effect(&self, effect: String) -> Result<(), PenumbraError> {
        self.setting(
            "effect".to_owned(),
            toml_edit::Value::from(effect).to_string(),
            Some(Property::Effect),
        )
        .await
    }

    async fn status(&self) -> PlaybackStatus {
        self.view.read().await.status
    }

    async fn track(&self) -> Option<TrackInfo> {
        self.view.read().await.track.clone()
    }

    async fn palette(&self) -> Palette {
        self.view.read().await.palette
    }

    async fn palette_source(&self) -> String {
        self.view.read().await.palette_source.as_str().to_owned()
    }

    async fn suppressed(&self) -> bool {
        false
    }

    async fn config_error(&self) -> String {
        self.view.read().await.config_error.clone()
    }

    async fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }
}
