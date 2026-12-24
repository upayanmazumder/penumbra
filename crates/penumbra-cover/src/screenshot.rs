//! `--windowed --screenshot <png>`: renders one frame from the daemon state into a PNG file.

use std::path::Path;

use anyhow::Context;
use penumbra_ipc::Penumbra1Proxy;
use penumbra_render::cover::{CoverFrame, CoverRenderer};
use penumbra_render::{Gpu, image};
use zbus::Connection;

use crate::bus;
use crate::state::ViewState;

/// The size of the screenshot in px.
pub(crate) const SIZE: (u32, u32) = (1280, 720);

/// Reads the daemon state, renders one frame and saves it as PNG at `path`.
pub(crate) fn run(runtime: &tokio::runtime::Runtime, path: &Path) -> anyhow::Result<()> {
    let (snapshot, art) = runtime.block_on(async {
        let connection = Connection::session()
            .await
            .context("cannot connect to the session bus")?;
        let proxy = Penumbra1Proxy::new(&connection).await?;
        let snapshot = bus::snapshot(&proxy)
            .await
            .context("cannot read the state of the daemon")?;
        let art = bus::load_art(snapshot.track.as_ref()).await;
        anyhow::Ok((snapshot, art))
    })?;
    let mut state = ViewState::new(bus::palette_or_fallback(&snapshot), snapshot.style);
    state.set_track(snapshot.track, art);
    let gpu = Gpu::new()?;
    let mut renderer = CoverRenderer::offscreen(&gpu)?;
    state.sync(&mut renderer, &gpu);
    let frame =
        renderer.render_image(&gpu, SIZE.0, SIZE.1, state.scene(), &CoverFrame::default())?;
    frame
        .save_with_format(path, image::ImageFormat::Png)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(())
}
