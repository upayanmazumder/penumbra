//! D-Bus proxy and interface for `dev.upayan.Penumbra1`.
//!
//! The API follows `docs/spec/dbus.md`.
//! Clients use [`Penumbra1Proxy`].
//! The daemon implements [`PenumbraService`] and serves it with [`serve`].

mod beat;
mod error;
mod interface;
mod proxy;
mod service;
mod track;
mod types;

pub use beat::BeatThrottle;
pub use error::PenumbraError;
pub use interface::{
    PenumbraInterface, Property, emit_beat, emit_palette_changed, emit_playback_changed,
    emit_track_changed, notify_property_changed, serve,
};
pub use proxy::Penumbra1Proxy;
pub use service::PenumbraService;
pub use track::{TrackError, TrackInfo};
pub use types::{EffectInfo, EffectSource, OutputInfo, PluginInfo, PluginKind, PluginState};

/// The well-known bus name of the daemon.
pub const BUS_NAME: &str = "dev.upayan.Penumbra";

/// The object path of the daemon.
pub const OBJECT_PATH: &str = "/dev/upayan/Penumbra";

/// The interface name.
pub const INTERFACE_NAME: &str = "dev.upayan.Penumbra1";
