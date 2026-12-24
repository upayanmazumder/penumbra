//! D-Bus: the single instance, the daemon state, its signals and the playback commands.

use std::path::Path;

use anyhow::Context;
use futures_util::StreamExt;
use penumbra_core::{Config, Palette, Rgb};
use penumbra_ipc::{Penumbra1Proxy, TrackInfo};
use penumbra_render::cover::{CoverStyle, style_name};
use penumbra_render::image;
use tokio::sync::mpsc::UnboundedSender;
use zbus::Connection;
use zbus::fdo::RequestNameFlags;

use crate::state::{FALLBACK_PALETTE, Update};

/// The bus name that the running viewer owns.
pub(crate) const COVER_BUS_NAME: &str = "dev.upayan.Penumbra.Cover";

/// The object path of the viewer.
pub(crate) const COVER_PATH: &str = "/dev/upayan/Penumbra/Cover";

/// The viewer side of the single instance: `Raise()` brings the window to the front.
pub(crate) struct CoverInterface {
    updates: UnboundedSender<Update>,
}

#[zbus::interface(name = "dev.upayan.Penumbra.Cover1")]
impl CoverInterface {
    async fn raise(&self) {
        let _ = self.updates.send(Update::Raise);
    }
}

#[zbus::proxy(
    interface = "dev.upayan.Penumbra.Cover1",
    default_service = "dev.upayan.Penumbra.Cover",
    default_path = "/dev/upayan/Penumbra/Cover"
)]
pub(crate) trait Cover1 {
    fn raise(&self) -> zbus::Result<()>;
}

/// The result of [`claim`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Claim {
    /// This process owns the name and shows the viewer.
    Owned,
    /// Another viewer owns the name. It got a `Raise` call.
    Raised,
}

/// Serves `Raise` and requests [`COVER_BUS_NAME`]. Raises the running viewer when the name has
/// an owner.
pub(crate) async fn claim(
    connection: &Connection,
    updates: UnboundedSender<Update>,
) -> anyhow::Result<Claim> {
    connection
        .object_server()
        .at(COVER_PATH, CoverInterface { updates })
        .await?;
    match connection
        .request_name_with_flags(COVER_BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
        .await
    {
        Ok(_) => Ok(Claim::Owned),
        Err(zbus::Error::NameTaken) => {
            let raised = async { Cover1Proxy::new(connection).await?.raise().await }.await;
            if let Err(err) = raised {
                eprintln!("penumbra-cover: cannot raise the running viewer: {err}");
            }
            Ok(Claim::Raised)
        }
        Err(err) => Err(err).context("cannot request the bus name"),
    }
}

/// The daemon state at startup.
#[derive(Debug, Default)]
pub(crate) struct Snapshot {
    pub(crate) track: Option<TrackInfo>,
    pub(crate) palette: Option<Palette>,
    pub(crate) style: CoverStyle,
}

fn parse_palette((primary, secondary): (String, String)) -> anyhow::Result<Palette> {
    let primary: Rgb = primary.parse()?;
    let secondary: Rgb = secondary.parse()?;
    Ok(Palette::new(primary, secondary))
}

/// Reads `Track`, `Palette` and the `[cover]` style from the daemon.
pub(crate) async fn snapshot(proxy: &Penumbra1Proxy<'_>) -> anyhow::Result<Snapshot> {
    let track = TrackInfo::from_dict(&proxy.track().await?)?;
    let palette = parse_palette(proxy.palette().await?)?;
    let config = proxy.get_config().await?;
    let style = Config::from_toml_str(&config)
        .map(|c| c.cover.style)
        .unwrap_or_default();
    Ok(Snapshot {
        track,
        palette: Some(palette),
        style,
    })
}

/// Decodes the art of a track. Returns `None` without art or when it cannot be read.
pub(crate) async fn load_art(info: Option<&TrackInfo>) -> Option<image::RgbaImage> {
    let path = info?.art_path.clone()?;
    let decoded = tokio::task::spawn_blocking(move || decode(&path)).await;
    match decoded {
        Ok(Ok(image)) => Some(image),
        Ok(Err(err)) => {
            eprintln!("penumbra-cover: {err:#}");
            None
        }
        Err(_) => None,
    }
}

fn decode(path: &Path) -> anyhow::Result<image::RgbaImage> {
    let image = image::ImageReader::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("cannot decode {}", path.display()))?;
    Ok(image.to_rgba8())
}

/// Forwards `TrackChanged`, `PaletteChanged` and `Beat` to `updates` until the channel closes.
pub(crate) async fn listen(
    proxy: Penumbra1Proxy<'static>,
    updates: UnboundedSender<Update>,
) -> anyhow::Result<()> {
    let mut tracks = proxy.receive_track_changed_signal().await?;
    let mut palettes = proxy.receive_palette_changed_signal().await?;
    let mut beats = proxy.receive_beat().await?;
    loop {
        let update = tokio::select! {
            Some(signal) = tracks.next() => {
                let args = signal.args()?;
                let info = match TrackInfo::from_dict(args.track()) {
                    Ok(info) => info,
                    Err(err) => {
                        eprintln!("penumbra-cover: ignored a track: {err}");
                        continue;
                    }
                };
                let art = load_art(info.as_ref()).await;
                Update::Track { info, art }
            }
            Some(signal) = palettes.next() => {
                let args = signal.args()?;
                let pair = (args.primary().clone(), args.secondary().clone());
                match parse_palette(pair) {
                    Ok(palette) => Update::Palette(palette),
                    Err(err) => {
                        eprintln!("penumbra-cover: ignored a palette: {err}");
                        continue;
                    }
                }
            }
            Some(signal) = beats.next() => Update::Beat(*signal.args()?.strength() as f32),
            else => return Ok(()),
        };
        if updates.send(update).is_err() {
            return Ok(());
        }
    }
}

/// A call to the daemon that a key asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    PlayPause,
    Seek(i64),
    Previous,
    Next,
    /// Persists the style with `SetSetting("cover.style", ...)`.
    SaveStyle(CoverStyle),
}

/// Returns the `SetSetting` value of a style: a TOML string.
pub(crate) fn style_value(style: CoverStyle) -> String {
    format!("\"{}\"", style_name(style))
}

/// Sends one command to the daemon.
pub(crate) async fn execute(proxy: &Penumbra1Proxy<'_>, command: Command) -> anyhow::Result<()> {
    match command {
        Command::PlayPause => proxy.play_pause().await?,
        Command::Seek(offset) => proxy.seek(offset).await?,
        Command::Previous => proxy.previous().await?,
        Command::Next => proxy.next().await?,
        Command::SaveStyle(style) => {
            proxy
                .set_setting("cover.style", &style_value(style))
                .await?;
        }
    }
    Ok(())
}

/// The palette of a snapshot, or the fallback.
pub(crate) fn palette_or_fallback(snapshot: &Snapshot) -> Palette {
    snapshot.palette.unwrap_or(FALLBACK_PALETTE)
}

#[cfg(test)]
mod tests;
