//! The optional link to the daemon on the session bus.
//!
//! The link runs on its own thread. The lock never waits for it. When the daemon is absent or
//! the bus fails, the lock shows no track and no controls.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use calloop::channel::Sender;
use futures_util::StreamExt;
use penumbra_ipc::{Penumbra1Proxy, TrackInfo};
use penumbra_render::image::RgbaImage;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::OwnedVariant;
use zbus::proxy::CacheProperties;

/// The seek step of the −15 s and +15 s buttons.
pub(crate) const SEEK_US: i64 = 15_000_000;

/// What the lock knows about the daemon and its track.
#[derive(Debug, Clone, Default)]
pub(crate) struct Media {
    /// True while the daemon answers on the bus.
    pub(crate) present: bool,
    pub(crate) title: String,
    pub(crate) artists: String,
    pub(crate) playing: bool,
    pub(crate) art_path: Option<PathBuf>,
    pub(crate) art: Option<Arc<RgbaImage>>,
}

/// A media request to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaCommand {
    PlayPause,
    Previous,
    Next,
    Seek(i64),
}

/// Starts the bus thread. Updates arrive on `updates`.
pub(crate) fn spawn(updates: Sender<Media>) -> UnboundedSender<MediaCommand> {
    let (tx, rx) = unbounded_channel();
    let spawned = std::thread::Builder::new()
        .name("penumbra-lock-bus".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(run(updates, rx)),
                Err(err) => eprintln!("penumbra-lock: no media controls: {err}"),
            }
        });
    if let Err(err) = spawned {
        eprintln!("penumbra-lock: no media controls: {err}");
    }
    tx
}

async fn run(updates: Sender<Media>, commands: UnboundedReceiver<MediaCommand>) {
    if let Err(err) = watch(&updates, commands).await {
        eprintln!("penumbra-lock: no media controls: {err}");
    }
    let _ = updates.send(Media::default());
}

async fn watch(
    updates: &Sender<Media>,
    mut commands: UnboundedReceiver<MediaCommand>,
) -> zbus::Result<()> {
    let connection = zbus::Connection::session().await?;
    let proxy = Penumbra1Proxy::builder(&connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let mut owners = proxy.inner().receive_owner_changed().await?;
    let mut tracks = proxy.receive_track_changed_signal().await?;
    let mut statuses = proxy.receive_playback_changed().await?;
    let mut media = read(&proxy, &Media::default()).await;
    let _ = updates.send(media.clone());
    loop {
        tokio::select! {
            Some(_) = owners.next() => media = read(&proxy, &media).await,
            Some(signal) = tracks.next() => {
                if let Ok(args) = signal.args() {
                    set_track(&mut media, args.track());
                }
            }
            Some(signal) = statuses.next() => {
                if let Ok(args) = signal.args() {
                    media.playing = args.status() == "Playing";
                }
            }
            command = commands.recv() => match command {
                Some(command) if media.present => send(&proxy, command).await,
                Some(_) => continue,
                None => return Ok(()),
            },
            else => return Ok(()),
        }
        let _ = updates.send(media.clone());
    }
}

/// Reads the daemon state. The daemon counts as present when it answers `Version`.
async fn read(proxy: &Penumbra1Proxy<'_>, old: &Media) -> Media {
    if proxy.version().await.is_err() {
        return Media::default();
    }
    let mut media = Media {
        present: true,
        playing: proxy.status().await.is_ok_and(|status| status == "Playing"),
        ..old.clone()
    };
    match proxy.track().await {
        Ok(track) => set_track(&mut media, &track),
        Err(_) => set_track(&mut media, &HashMap::new()),
    }
    media
}

fn set_track(media: &mut Media, dict: &HashMap<String, OwnedVariant>) {
    let info = TrackInfo::from_dict(dict)
        .ok()
        .flatten()
        .unwrap_or_default();
    media.title = info.track.title;
    media.artists = info.track.artists.join(", ");
    if media.art_path != info.art_path {
        media.art = info.art_path.as_deref().and_then(load_art);
        media.art_path = info.art_path;
    }
}

fn load_art(path: &std::path::Path) -> Option<Arc<RgbaImage>> {
    match penumbra_render::image::open(path) {
        Ok(image) => Some(Arc::new(image.to_rgba8())),
        Err(err) => {
            eprintln!("penumbra-lock: cannot read {}: {err}", path.display());
            None
        }
    }
}

async fn send(proxy: &Penumbra1Proxy<'_>, command: MediaCommand) {
    let result = match command {
        MediaCommand::PlayPause => proxy.play_pause().await,
        MediaCommand::Previous => proxy.previous().await,
        MediaCommand::Next => proxy.next().await,
        MediaCommand::Seek(offset) => proxy.seek(offset).await,
    };
    if let Err(err) = result {
        eprintln!("penumbra-lock: the daemon refused {command:?}: {err}");
    }
}
