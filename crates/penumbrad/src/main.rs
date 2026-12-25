mod config_file;
mod daemon;
mod desktop_bridge;
mod export;
mod flash;
mod pipeline;
mod plugins_bridge;
mod service;
mod transition;
#[cfg(feature = "tray")]
mod tray;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::Parser;
use penumbra_core::config::{ColorSource, Config};
use penumbra_core::{PlaybackStatus, paths};
use penumbra_ipc::{BUS_NAME, OBJECT_PATH, PenumbraInterface};
use penumbra_media::{ArtCache, MediaError};
use penumbra_plugins::PluginDirs;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::RwLock;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use zbus::Connection;
use zbus::fdo::RequestNameFlags;

use crate::daemon::{Daemon, Media, Playback, Snapshots, start_media};
use crate::desktop_bridge::Desktop;
use crate::pipeline::{Effects, Pipeline};
use crate::plugins_bridge::Plugins;
use crate::service::{Requests, Service, View};
use crate::transition::select_palette;

#[derive(Parser)]
#[command(version, about = "Run the Penumbra overlay daemon")]
struct Args {
    #[arg(long, hide = true)]
    config: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    let filter = EnvFilter::builder()
        .with_env_var("PENUMBRA_LOG")
        .with_default_directive(LevelFilter::INFO.into())
        .from_env_lossy();
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> Result<()> {
    let interrupt = signal(SignalKind::interrupt())?;
    let terminate = signal(SignalKind::terminate())?;
    let config_path = std::path::absolute(args.config.map_or_else(paths::config_file, Ok)?)?;
    let (_watcher, watch) = match config_file::watch(config_path.clone()) {
        Ok((watcher, receiver)) => (Some(watcher), Some(receiver)),
        Err(error) => {
            tracing::warn!(%error, path = %config_path.display(), "could not watch config");
            (None, None)
        }
    };
    let (mut daemon, requests) = start(config_path).await?;
    let result = daemon.run(requests, watch, interrupt, terminate).await;
    let stopped = daemon.pipeline.overlay.join();
    let released = daemon.conn.release_name(BUS_NAME).await;
    result?;
    stopped.context("could not stop the overlay")?;
    released.context("could not release the D-Bus name")?;
    Ok(())
}

async fn start(config_path: PathBuf) -> Result<(Daemon, Requests)> {
    let mut startup = read_config(&config_path);
    let view = Arc::new(RwLock::new(startup.view()));
    let mut initializing = view.write().await;
    let (service, requests) = Service::new(Arc::clone(&view));
    #[cfg(feature = "tray")]
    let actions = service.actions();
    let conn = Connection::session()
        .await
        .context("could not connect to the session bus")?;
    let server = conn.object_server();
    server
        .at(OBJECT_PATH, PenumbraInterface::new(service))
        .await?;
    // Install the object before claiming the name so the activation call can reach it.
    own_name(&conn).await?;
    let effects = Effects::load(&paths::effects_dir()?)?;
    if !effects
        .items
        .iter()
        .any(|effect| effect.name == startup.config.effect)
    {
        startup.fallback(format!("unknown effect {:?}", startup.config.effect));
    }
    let (media_handle, media) = startup.media(&conn).await?;
    *initializing = startup.view();
    initializing.effects.clone_from(&effects.items);
    initializing.media = Some(media_handle);
    let mut pipeline = Pipeline::new(effects, &startup.config, initializing.palette)?;
    match pipeline.prepare_audio(&startup.config).await {
        Ok(stream) => pipeline.audio = Some(stream),
        Err(error) => tracing::warn!(%error, "could not start audio capture"),
    }
    let (plugins, statuses) =
        Plugins::start(PluginDirs::from_env(), startup.config.plugins.clone()).await?;
    initializing.plugins = Some(statuses);
    let snapshots = Snapshots::new(&initializing);
    #[cfg(feature = "tray")]
    let tray = tray::Tray::start(&startup.config, &initializing.effects, actions);
    drop(initializing);
    let desktop = Desktop::start(
        conn.clone(),
        pipeline.overlay.backend(),
        startup.config.notifications.flash,
    );
    let iface = server.interface(OBJECT_PATH).await?;
    let daemon = Daemon {
        conn,
        iface,
        view,
        config_path,
        fingerprint: startup.fingerprint,
        config: startup.config,
        pipeline,
        media,
        art_cache: Arc::new(ArtCache::new(paths::cache_dir()?)),
        state: Playback::default(),
        snapshots,
        plugins,
        desktop,
        #[cfg(feature = "tray")]
        tray,
    };
    Ok((daemon, requests))
}

async fn own_name(conn: &Connection) -> Result<()> {
    match conn
        .request_name_with_flags(BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
        .await
    {
        Ok(_) => Ok(()),
        Err(zbus::Error::NameTaken) => bail!("penumbrad is already running"),
        Err(error) => Err(error).context("could not own the D-Bus name"),
    }
}

struct StartupConfig {
    config: Config,
    error: String,
    fingerprint: Option<u64>,
}

impl StartupConfig {
    fn view(&self) -> View {
        let (palette, palette_source) = select_palette(
            None,
            (self.config.colors.source == ColorSource::Custom).then_some(self.config.colors.custom),
            None,
            None,
            self.config.colors.fallback,
        );
        View {
            config: self.config.clone(),
            config_error: self.error.clone(),
            status: PlaybackStatus::Stopped,
            track: None,
            palette,
            palette_source,
            suppressed: false,
            outputs: Vec::new(),
            effects: Vec::new(),
            plugins: None,
            media: None,
        }
    }

    fn fallback(&mut self, error: String) {
        tracing::warn!(%error, "using default config");
        self.config = Config::default();
        self.error = error;
        self.fingerprint = None;
    }

    async fn media(&mut self, conn: &Connection) -> Result<Media> {
        match start_media(conn, &self.config).await {
            Err(error @ MediaError::Glob { .. }) => {
                self.fallback(error.to_string());
                Ok(start_media(conn, &self.config).await?)
            }
            result => Ok(result?),
        }
    }
}

fn read_config(path: &Path) -> StartupConfig {
    match config_file::read(path).and_then(|content| Ok((content.parse()?, content.fingerprint())))
    {
        Ok((config, fingerprint)) => StartupConfig {
            config,
            error: String::new(),
            fingerprint: Some(fingerprint),
        },
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "using default config");
            StartupConfig {
                config: Config::default(),
                error: format!("{error:#}"),
                fingerprint: None,
            }
        }
    }
}
