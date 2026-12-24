//! GameMode state from `com.feralinteractive.GameMode`.

use std::pin::Pin;

use futures_util::{Stream, StreamExt, stream};
use zbus::fdo::{DBusProxy, PropertiesProxy};
use zbus::proxy::{CacheProperties, MethodFlags};
use zbus::{Connection, OwnedVariant};

use crate::DesktopError;

const SERVICE: &str = "com.feralinteractive.GameMode";
const PATH: &str = "/com/feralinteractive/GameMode";
const INTERFACE: &str = "com.feralinteractive.GameMode";
const CLIENT_COUNT: &str = "ClientCount";

type Triggers = Pin<Box<dyn Stream<Item = ()> + Send>>;

/// Watches whether GameMode is active.
///
/// GameMode is active while its `ClientCount` property is above zero. A missing service counts
/// as inactive. The watcher never starts the service.
pub struct GameModeWatcher {
    properties: PropertiesProxy<'static>,
    triggers: Triggers,
    last: Option<bool>,
}

impl std::fmt::Debug for GameModeWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GameModeWatcher")
            .field("last", &self.last)
            .finish_non_exhaustive()
    }
}

impl GameModeWatcher {
    /// Subscribes to GameMode on the given connection, usually the session bus.
    pub async fn new(connection: &Connection) -> Result<Self, DesktopError> {
        let properties = PropertiesProxy::builder(connection)
            .destination(SERVICE)
            .path(PATH)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let changed = properties
            .receive_properties_changed()
            .await?
            .filter(|signal| {
                let ours = signal
                    .args()
                    .is_ok_and(|args| args.interface_name().as_str() == INTERFACE);
                std::future::ready(ours)
            })
            .map(|_| ());
        let owners = DBusProxy::new(connection)
            .await?
            .receive_name_owner_changed_with_args(&[(0, SERVICE)])
            .await?
            .map(|_| ());
        Ok(Self {
            properties,
            triggers: Box::pin(stream::select(changed, owners)),
            last: None,
        })
    }

    /// Reads whether GameMode is active now.
    pub async fn active(&self) -> bool {
        self.client_count().await.is_some_and(|count| count > 0)
    }

    /// Waits for the next state.
    ///
    /// The first call returns the current state. Later calls return only when the state
    /// changes. It returns `None` when the connection closes.
    pub async fn next(&mut self) -> Option<bool> {
        if self.last.is_none() {
            let active = self.active().await;
            self.last = Some(active);
            return Some(active);
        }
        loop {
            self.triggers.next().await?;
            let active = self.active().await;
            if self.last != Some(active) {
                self.last = Some(active);
                return Some(active);
            }
        }
    }

    /// Reads `ClientCount` without starting the service. Any error means no service.
    async fn client_count(&self) -> Option<i64> {
        let value: OwnedVariant = self
            .properties
            .inner()
            .call_with_flags(
                "Get",
                MethodFlags::NO_AUTO_START,
                &(INTERFACE, CLIENT_COUNT),
            )
            .await
            .ok()??;
        count_of(&value)
    }
}

/// GameMode declares `ClientCount` as `i`. Other integer types are accepted too.
fn count_of(value: &OwnedVariant) -> Option<i64> {
    if let Ok(count) = i32::try_from(value) {
        return Some(i64::from(count));
    }
    if let Ok(count) = u32::try_from(value) {
        return Some(i64::from(count));
    }
    i64::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use zbus::{OwnedVariant, Variant};

    use super::count_of;

    fn owned(value: Variant<'static>) -> OwnedVariant {
        OwnedVariant::try_from(value).unwrap()
    }

    #[test]
    fn reads_the_count_types() {
        assert_eq!(count_of(&owned(Variant::from(2i32))), Some(2));
        assert_eq!(count_of(&owned(Variant::from(3u32))), Some(3));
        assert_eq!(count_of(&owned(Variant::from(-1i64))), Some(-1));
        assert_eq!(count_of(&owned(Variant::from("two"))), None);
    }
}
