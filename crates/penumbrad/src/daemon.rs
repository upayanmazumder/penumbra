use std::future::pending;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use penumbra_core::config::{ColorSource, Config};
use penumbra_core::{Event, Palette, PlaybackStatus, Track};
use penumbra_ipc::{
    BeatThrottle, OutputInfo, PenumbraInterface, Property, TrackInfo, emit_beat,
    emit_palette_changed, emit_playback_changed, emit_track_changed, notify_property_changed,
};
use penumbra_media::{ArtCache, MediaEvent, MediaHandle, PlayerRules};
use penumbra_surface::OverlayEvent;
use tokio::signal::unix::Signal;
use tokio::sync::{RwLock, mpsc};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};
use zbus::Connection;
use zbus::object_server::InterfaceRef;

use crate::desktop_bridge::Desktop;
use crate::pipeline::Pipeline;
use crate::plugins_bridge::Plugins;
use crate::service::{Action, Requests, Service, View};
use crate::transition::select_palette;
#[cfg(feature = "tray")]
use crate::tray::Tray;

mod config;
mod control;
mod snapshot;

pub(crate) use snapshot::Snapshots;

const RELOAD_DEBOUNCE: Duration = Duration::from_millis(250);
const SHUTDOWN_FADE: Duration = Duration::from_millis(200);
const BEAT_SAMPLE: Duration = Duration::from_millis(24);

pub(crate) type Media = (MediaHandle, mpsc::Receiver<MediaEvent>);
type Art = (Option<PathBuf>, Option<Palette>);

pub(crate) struct Daemon {
    pub conn: Connection,
    pub iface: InterfaceRef<PenumbraInterface<Service>>,
    pub view: Arc<RwLock<View>>,
    pub config_path: PathBuf,
    pub fingerprint: Option<u64>,
    pub config: Config,
    pub pipeline: Pipeline,
    pub media: mpsc::Receiver<MediaEvent>,
    pub art_cache: Arc<ArtCache>,
    pub state: Playback,
    pub snapshots: Snapshots,
    pub plugins: Plugins,
    pub desktop: Desktop,
    #[cfg(feature = "tray")]
    pub tray: Tray,
}

#[derive(Default)]
pub(crate) struct Playback {
    status: PlaybackStatus,
    album: Option<Palette>,
    // The outer option distinguishes a cached unchanged palette from a pending transform.
    plugin_palette: Option<Option<Palette>>,
    override_palette: Option<Palette>,
    art: Option<JoinHandle<Art>>,
    beat_sample: Option<Instant>,
    last_beat: f32,
    throttle: BeatThrottle,
}

impl Daemon {
    pub(crate) async fn run(
        &mut self,
        mut requests: Requests,
        mut watch: Option<mpsc::Receiver<()>>,
        mut interrupt: Signal,
        mut terminate: Signal,
    ) -> Result<()> {
        let mut debounce = None;
        let mut plugin_debounce = None;
        loop {
            let frame = self.pipeline.render(&self.config, Instant::now())?;
            tokio::select! {
                _ = interrupt.recv() => break,
                _ = terminate.recv() => break,
                request = requests.recv() => {
                    let (action, response) = request.context("D-Bus request channel closed")?;
                    #[cfg(feature = "tray")]
                    if matches!(action, Action::Quit) {
                        let _ = response.send(Ok(()));
                        break;
                    }
                    let _ = response.send(self.action(action).await);
                }
                event = self.media.recv() => {
                    match event.context("the media tracker stopped")? {
                        MediaEvent::Active(track) => self.track(track).await,
                        MediaEvent::Status(status) => self.status(status).await?,
                    }
                }
                event = self.pipeline.overlay.events().recv() => {
                    let OverlayEvent::Outputs(outputs) = event.context("the overlay stopped")?;
                    self.view.write().await.outputs = outputs.into_iter().map(|output| OutputInfo {
                        connector: output.name,
                        lit: output.lit,
                    }).collect();
                }
                event = self.desktop.events.recv() => {
                    self.desktop_event(event.context("desktop event channel closed")?).await?;
                }
                command = self.plugins.commands.recv() => {
                    let command = command.context("plugin worker stopped")?;
                    if let Err(error) = self.action(Action::Command(command)).await {
                        tracing::warn!(%error, "plugin command failed");
                    }
                }
                changed = self.plugins.changes.recv() => {
                    changed.context("plugin directory watcher stopped")?;
                    plugin_debounce = Some(Instant::now() + RELOAD_DEBOUNCE);
                }
                () = deadline(plugin_debounce) => {
                    plugin_debounce = None;
                    self.reload_plugins().await;
                    self.update_palette(false).await;
                }
                result = wait_for_art(&mut self.state.art) => {
                    self.state.art = None;
                    self.art(result).await;
                }
                event = watch_event(&mut watch) => {
                    if event.is_some() {
                        debounce = Some(Instant::now() + RELOAD_DEBOUNCE);
                    } else {
                        watch = None;
                    }
                }
                () = deadline(debounce) => {
                    debounce = None;
                    let _ = self.reload(true).await;
                }
                () = deadline(self.state.beat_sample) => self.beat().await,
                () = deadline(frame) => {}
            }
        }
        self.fade_out().await
    }

    async fn fade_out(&mut self) -> Result<()> {
        if let Some(art) = self.state.art.take() {
            art.abort();
        }
        self.pipeline.flash = None;
        self.pipeline.fade.shutdown(Instant::now(), SHUTDOWN_FADE);
        while let Some(next) = self.pipeline.render(&self.config, Instant::now())? {
            sleep_until(next).await;
        }
        Ok(())
    }

    async fn sync_media(&mut self) -> Result<()> {
        let mut track = None;
        let mut status = PlaybackStatus::Stopped;
        while let Ok(event) = self.media.try_recv() {
            match event {
                MediaEvent::Active(next) => track = next,
                MediaEvent::Status(next) => status = next,
            }
        }
        self.track(track).await;
        self.status(status).await
    }

    async fn status(&mut self, status: PlaybackStatus) -> Result<()> {
        if self.state.status == status {
            return Ok(());
        }
        self.state.status = status;
        self.state.beat_sample = (status == PlaybackStatus::Playing).then(Instant::now);
        self.state.last_beat = 0.0;
        self.view.write().await.status = status;
        self.pipeline
            .configure(&self.config, status, &self.desktop.state)?;
        self.publish(false).await;
        self.notify(Property::Status).await;
        log_signal(emit_playback_changed(self.iface.signal_emitter(), status).await);
        self.dispatch(Event::PlaybackChanged(status)).await;
        Ok(())
    }

    async fn track(&mut self, track: Option<Track>) {
        let mut view = self.view.write().await;
        if view.track.as_ref().map(|info| &info.track) == track.as_ref() {
            return;
        }
        if let Some(task) = self.state.art.take() {
            task.abort();
        }
        let url = track.as_ref().and_then(|track| track.art_url.clone());
        let track = track.map(TrackInfo::from);
        view.track = track.clone();
        drop(view);
        self.publish(false).await;
        self.track_changed(track.as_ref()).await;
        self.dispatch(Event::TrackChanged(track.map(|info| info.track)))
            .await;
        if let Some(url) = url {
            let cache = Arc::clone(&self.art_cache);
            self.state.art = Some(tokio::spawn(resolve_art(cache, url)));
        } else {
            self.state.album = None;
            self.state.plugin_palette = None;
            self.update_palette(false).await;
        }
    }

    async fn art(&mut self, art: Option<Art>) {
        let (path, palette) = art.unwrap_or_default();
        let mut view = self.view.write().await;
        let changed = view
            .track
            .as_mut()
            .filter(|track| track.art_path != path)
            .map(|track| {
                track.art_path = path;
                track.clone()
            });
        drop(view);
        if let Some(track) = changed {
            self.track_changed(Some(&track)).await;
        }
        self.state.album = palette;
        self.state.plugin_palette = None;
        self.update_palette(true).await;
    }

    async fn track_changed(&self, track: Option<&TrackInfo>) {
        self.notify(Property::Track).await;
        log_signal(emit_track_changed(self.iface.signal_emitter(), track).await);
    }

    async fn update_palette(&mut self, refresh_art: bool) {
        let colors = &self.config.colors;
        let custom = (colors.source == ColorSource::Custom).then_some(colors.custom);
        if self.state.override_palette.is_none()
            && custom.is_none()
            && self.state.plugin_palette.is_none()
            && let Some(album) = self.state.album
        {
            self.state.plugin_palette = Some(self.plugins.transform(album).await);
        }
        let (palette, source) = select_palette(
            self.state.override_palette,
            custom,
            self.state.plugin_palette.flatten(),
            self.state.album,
            colors.fallback,
        );
        let mut view = self.view.write().await;
        let palette_changed = view.palette != palette;
        let source_changed = view.palette_source != source;
        view.palette = palette;
        view.palette_source = source;
        self.snapshots.update(&view, refresh_art);
        drop(view);
        if palette_changed {
            self.pipeline.palette.set(palette, Instant::now());
            self.notify(Property::Palette).await;
            log_signal(emit_palette_changed(self.iface.signal_emitter(), palette).await);
            self.dispatch(Event::PaletteChanged(palette)).await;
        }
        if source_changed {
            self.notify(Property::PaletteSource).await;
        }
    }

    async fn beat(&mut self) {
        let now = Instant::now();
        let value = self.pipeline.shared.audio.load().beat;
        let is_hit = value > 0.0 && value > self.state.last_beat;
        self.state.last_beat = value;
        self.state.beat_sample = Some(now + BEAT_SAMPLE);
        if is_hit && self.state.throttle.allow(now.into_std()) {
            log_signal(emit_beat(self.iface.signal_emitter(), f64::from(value)).await);
            self.dispatch(Event::Beat(value)).await;
        }
    }

    async fn reload_plugins(&mut self) {
        self.plugins.reload(self.config.plugins.clone()).await;
        self.state.plugin_palette = None;
    }

    async fn publish(&mut self, refresh_art: bool) {
        let view = self.view.read().await;
        self.snapshots.update(&view, refresh_art);
    }

    async fn dispatch(&self, event: Event) {
        self.plugins.dispatch(event, self.snapshots.current()).await;
    }

    async fn notify(&self, property: Property) {
        log_signal(notify_property_changed(&self.iface, property).await);
    }
}

pub(crate) async fn start_media(
    conn: &Connection,
    config: &Config,
) -> Result<Media, penumbra_media::MediaError> {
    penumbra_media::spawn(conn.clone(), PlayerRules::from(&config.players)).await
}

async fn resolve_art(cache: Arc<ArtCache>, url: String) -> Art {
    let path = match cache.resolve(&url).await {
        Ok(path) => path,
        Err(error) => {
            tracing::warn!(%error, "could not resolve album art");
            return (None, None);
        }
    };
    let art = path.clone();
    let palette = match tokio::task::spawn_blocking(move || extract_palette(&art)).await {
        Ok(Ok(palette)) => Some(palette),
        Ok(Err(error)) => {
            tracing::warn!(%error, path = %path.display(), "could not extract album colors");
            None
        }
        Err(error) => {
            tracing::warn!(%error, "the palette worker stopped");
            None
        }
    };
    (Some(path), palette)
}

fn extract_palette(path: &Path) -> Result<Palette> {
    Ok(penumbra_palette::extract(&std::fs::read(path)?)?)
}

async fn wait_for_art(task: &mut Option<JoinHandle<Art>>) -> Option<Art> {
    match task {
        Some(task) => match task.await {
            Ok(art) => Some(art),
            Err(error) => {
                tracing::warn!(%error, "the album art task stopped");
                None
            }
        },
        None => pending().await,
    }
}

async fn watch_event(watch: &mut Option<mpsc::Receiver<()>>) -> Option<()> {
    match watch {
        Some(watch) => watch.recv().await,
        None => pending().await,
    }
}

async fn deadline(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => pending().await,
    }
}

fn log_signal(result: zbus::Result<()>) {
    if let Err(error) = result {
        tracing::debug!(%error, "could not emit a D-Bus signal");
    }
}
