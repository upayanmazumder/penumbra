//! Desktop watchers for penumbra.
//!
//! The daemon hides the glow while a fullscreen window or GameMode is active.
//! It can flash the glow when a notification arrives.
//!
//! - [`FullscreenWatcher`] reports `(output name, fullscreen)` per output.
//! - [`GameModeWatcher`] reports whether a GameMode client is registered.
//! - [`NotificationWatcher`] reports the app name of each notification.
//!
//! The config keys live in the `[behavior]` and `[notifications]` sections of
//! `docs/spec/config.md`.

mod error;
mod fullscreen;
mod gamemode;
mod notification;

pub use error::DesktopError;
pub use fullscreen::{Backend, FullscreenChange, FullscreenWatcher};
pub use gamemode::GameModeWatcher;
pub use notification::NotificationWatcher;
