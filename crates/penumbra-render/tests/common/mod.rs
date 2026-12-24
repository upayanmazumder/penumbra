//! Shared helpers for the GPU tests.

use penumbra_render::Gpu;

/// Opens the GPU, or prints why the test skips and returns `None`.
pub fn gpu() -> Option<Gpu> {
    match Gpu::new() {
        Ok(gpu) => Some(gpu),
        Err(err) => {
            println!("skipped: {err}");
            None
        }
    }
}
