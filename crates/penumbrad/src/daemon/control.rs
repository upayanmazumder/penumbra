use std::time::Duration;

use anyhow::Result;
use penumbra_core::{Command, Event, Palette, Rgb};
use penumbra_ipc::{PenumbraError, Property};
use tokio::time::Instant;

use crate::desktop_bridge::DesktopEvent;
use crate::flash::{self, FlashFade};
use crate::service::{Action, launch, player_command};

use super::Daemon;

impl Daemon {
    pub(super) async fn action(&mut self, action: Action) -> Result<(), PenumbraError> {
        match action {
            Action::Setting {
                key,
                text,
                auto_property,
            } => self.set_setting(key, text, auto_property).await,
            Action::Command(command) => self.command(command).await,
            #[cfg(feature = "tray")]
            Action::Settings => launch("penumbra-settings"),
            #[cfg(feature = "tray")]
            Action::Quit => unreachable!("the daemon loop handles Quit"),
        }
    }

    async fn command(&mut self, command: Command) -> Result<(), PenumbraError> {
        match command {
            Command::SetEnabled(enabled) => {
                self.set_setting("enabled".into(), enabled.to_string(), None)
                    .await
            }
            Command::SetEffect(effect) => {
                self.set_setting(
                    "effect".into(),
                    toml_edit::Value::from(effect).to_string(),
                    None,
                )
                .await
            }
            Command::SetPalette(palette) => {
                self.override_palette(Some(palette)).await;
                Ok(())
            }
            Command::ClearPalette => {
                self.override_palette(None).await;
                Ok(())
            }
            Command::SetSetting { key, value } => {
                self.set_setting(key, value.to_string(), None).await
            }
            Command::Flash { color, duration } => {
                self.flash(color, duration);
                Ok(())
            }
            Command::Player(command) => player_command(&self.view, command).await,
            Command::ShowCover => launch("penumbra-cover"),
            Command::Reload => self.reload(false).await,
        }
    }

    async fn override_palette(&mut self, palette: Option<Palette>) {
        self.state.override_palette = palette;
        self.update_palette(false).await;
    }

    fn flash(&mut self, color: Option<Rgb>, duration: Duration) {
        let color = color.unwrap_or_else(|| self.snapshots.current().palette.primary);
        self.pipeline.flash = Some(FlashFade::new(color, duration, Instant::now()));
    }

    pub(super) async fn desktop_event(&mut self, event: DesktopEvent) -> Result<()> {
        let (changed, hook) = match event {
            DesktopEvent::Fullscreen(change) => {
                let state = &mut self.desktop.state.fullscreen;
                let changed = if change.fullscreen {
                    state.insert(change.output.clone())
                } else {
                    state.remove(&change.output)
                };
                (
                    changed && self.config.behavior.hide_on_fullscreen,
                    Some(Event::from(change)),
                )
            }
            DesktopEvent::FullscreenStopped => {
                let changed = !self.desktop.state.fullscreen.is_empty();
                self.desktop.state.fullscreen.clear();
                (changed && self.config.behavior.hide_on_fullscreen, None)
            }
            DesktopEvent::GameMode(active) => {
                let changed = self.desktop.state.gamemode != active;
                self.desktop.state.gamemode = active;
                (changed && self.config.behavior.hide_on_gamemode, None)
            }
            DesktopEvent::Notification(app) => {
                if let Some((color, duration)) =
                    flash::notification(&self.config.notifications, &app)
                {
                    self.flash(color, duration);
                }
                return Ok(());
            }
        };
        if changed {
            self.pipeline
                .configure(&self.config, self.state.status, &self.desktop.state)?;
            self.update_suppressed().await;
        }
        if let Some(event) = hook {
            self.dispatch(event).await;
        }
        Ok(())
    }

    pub(super) async fn update_suppressed(&self) {
        let suppressed = self
            .desktop
            .state
            .suppressed(&self.config.behavior, &self.config.outputs);
        let mut view = self.view.write().await;
        if view.suppressed != suppressed {
            view.suppressed = suppressed;
            drop(view);
            self.notify(Property::Suppressed).await;
        }
    }
}
