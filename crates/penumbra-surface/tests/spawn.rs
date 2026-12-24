//! Backend selection without a display.

use std::sync::Arc;

use penumbra_render::{EffectRegistry, Gpu};
use penumbra_surface::{BackendKind, OverlayShared, SurfaceError, spawn};

fn display_set() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

#[test]
fn auto_without_a_display_reports_no_display() -> anyhow::Result<()> {
    if display_set() {
        println!("skipped: a display is set");
        return Ok(());
    }
    let gpu = match Gpu::new() {
        Ok(gpu) => Arc::new(gpu),
        Err(err) => {
            println!("skipped: {err}");
            return Ok(());
        }
    };
    let registry = Arc::new(EffectRegistry::new(&gpu)?);
    let shared = Arc::new(OverlayShared::default());
    let result = spawn(BackendKind::Auto, gpu, registry, shared);
    assert!(matches!(result, Err(SurfaceError::NoDisplay)), "{result:?}");
    Ok(())
}
