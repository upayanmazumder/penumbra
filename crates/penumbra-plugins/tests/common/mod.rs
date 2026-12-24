//! Helpers shared by the integration tests.

use std::path::{Path, PathBuf};

use penumbra_core::config::PluginsConfig;
use penumbra_core::{Palette, Rgb};
use penumbra_plugins::{PluginDirs, PluginSet, PluginStatus};

/// The `examples/` directory at the repository root.
pub fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

pub fn palette() -> Palette {
    Palette::new(Rgb::new(0x12, 0x34, 0x56), Rgb::new(0, 0, 0))
}

/// The palette with the complement of primary as secondary.
pub fn complemented(p: Palette) -> Palette {
    let c = p.primary;
    Palette::new(c, Rgb::new(255 - c.r, 255 - c.g, 255 - c.b))
}

/// Loads only Lua and WASM plugins from one directory.
pub fn load(dir: &Path, call_budget_ms: u32) -> (PluginSet, Vec<PluginStatus>) {
    let dirs = PluginDirs {
        plugins: vec![dir.to_owned()],
        hooks: Vec::new(),
    };
    let config = PluginsConfig {
        hooks: false,
        call_budget_ms,
        ..PluginsConfig::default()
    };
    PluginSet::load(&dirs, &config)
}
