use anyhow::Result;
use penumbra_core::Event;
use penumbra_core::config::Config;
use penumbra_ipc::{PenumbraError, Property};

use crate::config_file::{self, PendingWrite};

use super::{Daemon, start_media};

impl Daemon {
    pub(super) async fn reload(&mut self, from_watch: bool) -> Result<(), PenumbraError> {
        let result = self.reload_config(from_watch).await;
        let error = match &result {
            Ok(()) => String::new(),
            Err(error) => {
                tracing::warn!(%error, "could not reload config");
                format!("{error:#}")
            }
        };
        self.set_config_error(error).await;
        result.map_err(|error| PenumbraError::config(format!("{error:#}")))
    }

    async fn reload_config(&mut self, from_watch: bool) -> Result<()> {
        let path = self.config_path.clone();
        let content = tokio::task::spawn_blocking(move || config_file::read(&path)).await??;
        let hash = content.fingerprint();
        if from_watch
            && self.fingerprint == Some(hash)
            && self.view.read().await.config_error.is_empty()
        {
            return Ok(());
        }
        let next = content.parse()?;
        self.validate_effect(&next).await?;
        self.apply_config(next, None, None, !from_watch).await?;
        self.fingerprint = Some(hash);
        Ok(())
    }

    pub(super) async fn set_setting(
        &mut self,
        key: String,
        text: String,
        auto_property: Option<Property>,
    ) -> Result<(), PenumbraError> {
        let path = self.config_path.clone();
        let config = self.config.clone();
        let (pending, next) =
            tokio::task::spawn_blocking(move || PendingWrite::prepare(path, config, &key, &text))
                .await
                .map_err(PenumbraError::config)??;
        self.validate_effect(&next)
            .await
            .map_err(PenumbraError::invalid_argument)?;
        self.apply_config(next, Some(pending), auto_property, false)
            .await
            .map_err(PenumbraError::config)?;
        self.set_config_error(String::new()).await;
        Ok(())
    }

    async fn validate_effect(&self, config: &Config) -> Result<()> {
        anyhow::ensure!(
            self.view
                .read()
                .await
                .effects
                .iter()
                .any(|effect| effect.name == config.effect),
            "unknown effect {:?}",
            config.effect
        );
        Ok(())
    }

    async fn apply_config(
        &mut self,
        next: Config,
        write: Option<PendingWrite>,
        auto_property: Option<Property>,
        reload_plugins: bool,
    ) -> Result<()> {
        let new_media = if next.players != self.config.players {
            Some(start_media(&self.conn, &next).await?)
        } else {
            None
        };
        let new_audio = if next.audio != self.config.audio
            || next.glow.beat_decay_ms != self.config.glow.beat_decay_ms
        {
            Some(self.pipeline.prepare_audio(&next).await?)
        } else {
            None
        };
        if let Some(write) = write {
            self.fingerprint = Some(tokio::task::spawn_blocking(move || write.commit()).await??);
        }
        if let Some(audio) = new_audio {
            self.pipeline.audio = Some(audio);
        }
        self.pipeline
            .configure(&next, self.state.status, &self.desktop.state)?;
        let enabled_changed = self.config.enabled != next.enabled;
        let effect_changed = self.config.effect != next.effect;
        let reload_plugins = reload_plugins || self.config.plugins != next.plugins;
        self.view.write().await.config = next.clone();
        self.config = next;
        self.desktop
            .set_notifications(self.config.notifications.flash);
        self.update_suppressed().await;
        #[cfg(feature = "tray")]
        self.tray.update(&self.config);
        if reload_plugins {
            self.reload_plugins().await;
        }
        if let Some((handle, events)) = new_media {
            self.view.write().await.media = Some(handle);
            self.media = events;
            self.sync_media().await?;
        }
        self.publish(false).await;
        if enabled_changed {
            if auto_property != Some(Property::Enabled) {
                self.notify(Property::Enabled).await;
            }
            self.dispatch(Event::EnabledChanged(self.config.enabled))
                .await;
        }
        if effect_changed && auto_property != Some(Property::Effect) {
            self.notify(Property::Effect).await;
        }
        self.update_palette(false).await;
        Ok(())
    }

    async fn set_config_error(&self, error: String) {
        let mut view = self.view.write().await;
        if view.config_error != error {
            view.config_error = error;
            drop(view);
            self.notify(Property::ConfigError).await;
        }
    }
}
