//! The GPU renderer of penumbra: edge effects, offscreen rendering and cover styles.
//!
//! The effect contract is in `docs/spec/effects.md`.

pub mod cover;
mod effect;
mod error;
mod gpu;
mod offscreen;
mod params;
mod pipeline;
mod target;

pub use effect::{BUILTIN_EFFECTS, EffectRegistry, UNIFORM_SIZE, check_effect};
pub use error::RenderError;
pub use gpu::Gpu;
pub use offscreen::render_offscreen;
pub use params::{BREATHE_PERIOD_S, Flash, RenderParams, frame_uniforms, motion_beat};
pub use target::{EffectTarget, choose_alpha_mode};

pub use image;
pub use wgpu;
