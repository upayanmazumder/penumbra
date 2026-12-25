use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use penumbra_audio::{Analyzer, AudioStream, SourceKind};
use penumbra_core::config::{AudioSource, Config};
use penumbra_core::{Palette, PlaybackStatus};
use penumbra_ipc::{EffectInfo, EffectSource};
use penumbra_render::{BUILTIN_EFFECTS, EffectRegistry, Gpu, RenderParams};
use penumbra_surface::{BackendKind, OverlayConfig, OverlayHandle, OverlayShared, SurfaceCommand};
use tokio::time::Instant;

use crate::desktop_bridge::DesktopState;
use crate::flash::FlashFade;
use crate::transition::{Fade, PaletteFade};

pub(crate) struct Effects {
    gpu: Arc<Gpu>,
    registry: Arc<EffectRegistry>,
    pub items: Vec<EffectInfo>,
}

impl Effects {
    pub(crate) fn load(dir: &Path) -> Result<Self> {
        let gpu = Arc::new(Gpu::new().context("could not start the renderer")?);
        let (registry, failures) = EffectRegistry::with_user_dir(&gpu, dir)?;
        for (effect, error) in failures {
            tracing::warn!(%effect, %error, "could not load effect");
        }
        let items = registry
            .names()
            .map(|name| EffectInfo {
                name: name.to_owned(),
                source: if BUILTIN_EFFECTS.iter().any(|(builtin, _)| *builtin == name) {
                    EffectSource::Builtin
                } else {
                    EffectSource::File(dir.join(name).with_extension("wgsl"))
                },
            })
            .collect();
        Ok(Self {
            gpu,
            registry: Arc::new(registry),
            items,
        })
    }
}

pub(crate) struct Pipeline {
    pub overlay: OverlayHandle,
    pub shared: Arc<OverlayShared>,
    pub audio: Option<AudioStream>,
    pub fade: Fade,
    pub palette: PaletteFade,
    pub flash: Option<FlashFade>,
    overlay_config: OverlayConfig,
}

impl Pipeline {
    pub(crate) fn new(effects: Effects, config: &Config, palette: Palette) -> Result<Self> {
        let shared = Arc::new(OverlayShared::default());
        let now = Instant::now();
        let fade = Fade::new(now);
        shared.params.store(Arc::new(RenderParams {
            glow: config.glow.clone(),
            palette,
            opacity: 0.0,
            flash: Default::default(),
        }));
        let overlay = penumbra_surface::spawn(
            BackendKind::Auto,
            effects.gpu,
            effects.registry,
            Arc::clone(&shared),
        )
        .context("could not start the overlay")?;
        tracing::info!(backend = ?overlay.backend(), "started the overlay");
        let mut pipeline = Self {
            overlay,
            shared,
            fade,
            palette: PaletteFade::new(palette, now),
            flash: None,
            overlay_config: OverlayConfig::default(),
            audio: None,
        };
        pipeline.configure(config, PlaybackStatus::Stopped, &DesktopState::default())?;
        Ok(pipeline)
    }

    pub(crate) async fn prepare_audio(&self, config: &Config) -> Result<AudioStream> {
        let output = Arc::clone(&self.shared.audio);
        let kind = match config.audio.source {
            AudioSource::Auto => SourceKind::Auto,
            AudioSource::Pipewire => SourceKind::PipeWire,
            AudioSource::Pulse => SourceKind::Pulse,
            AudioSource::Synthetic => SourceKind::Synthetic {
                bpm: config.audio.synthetic_bpm,
            },
        };
        let decay = millis(config.glow.beat_decay_ms);
        let sensitivity = config.audio.sensitivity as f32;
        let stream = tokio::task::spawn_blocking(move || {
            let analyzer = Analyzer::new(48_000, sensitivity, decay);
            penumbra_audio::start(kind, analyzer, output)
        })
        .await??;
        tracing::info!(backend = stream.backend(), "started audio capture");
        Ok(stream)
    }

    pub(crate) fn configure(
        &mut self,
        config: &Config,
        status: PlaybackStatus,
        desktop: &DesktopState,
    ) -> Result<()> {
        let overlay = OverlayConfig {
            effect: config.effect.clone(),
            outputs: config.outputs.clone(),
            suppressed_outputs: if config.behavior.hide_on_fullscreen {
                desktop.fullscreen.clone()
            } else {
                Default::default()
            },
            suppress_all: desktop.hide_all(&config.behavior),
            keep_awake: config.keep_awake_while_playing
                && config.enabled
                && status == PlaybackStatus::Playing,
        };
        let geometry_changed = {
            let previous = self.shared.params.load();
            previous.glow.thickness != config.glow.thickness
                || previous.glow.spread != config.glow.spread
        };
        let now = Instant::now();
        self.fade.set(
            config.enabled,
            status,
            millis(config.behavior.idle_timeout_ms),
            millis(config.behavior.fade_ms),
            now,
        );
        if self.overlay_config != overlay || geometry_changed {
            // Rebuilding strips reads their geometry from the current render params.
            self.render(config, now)?;
            self.overlay
                .send(SurfaceCommand::Configure(overlay.clone()))?;
            self.overlay_config = overlay;
        }
        Ok(())
    }

    pub(crate) fn render(&mut self, config: &Config, now: Instant) -> Result<Option<Instant>> {
        let flash = self
            .flash
            .as_ref()
            .map(|flash| flash.flash(now))
            .unwrap_or_default();
        let next_flash = self.flash.as_ref().and_then(|flash| flash.next_frame(now));
        if next_flash.is_none() {
            self.flash = None;
        }
        let opacity = self.fade.opacity(now);
        let palette = self.palette.palette(now);
        let old = self.shared.params.load();
        if old.opacity != opacity
            || old.palette != palette
            || old.glow != config.glow
            || old.flash != flash
        {
            let wake = (old.opacity == 0.0 && old.flash.intensity == 0.0)
                && (opacity > 0.0 || flash.intensity > 0.0);
            self.shared.params.store(Arc::new(RenderParams {
                glow: config.glow.clone(),
                palette,
                opacity,
                flash,
            }));
            if wake {
                self.overlay.send(SurfaceCommand::Wake)?;
            }
        }
        let next_palette = (opacity > 0.0)
            .then(|| self.palette.next_frame(now))
            .flatten();
        Ok([self.fade.next_frame(now), next_palette, next_flash]
            .into_iter()
            .flatten()
            .min())
    }
}

fn millis(ms: u32) -> Duration {
    Duration::from_millis(u64::from(ms))
}
