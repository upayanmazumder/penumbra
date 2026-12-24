//! The connection to `penumbrad`.

use penumbra_ipc::{BUS_NAME, OBJECT_PATH, Penumbra1Proxy};
use zbus::Connection;
use zbus::fdo::PropertiesProxy;
use zbus::proxy::CacheProperties;

use crate::error::{Exit, Failure};

/// Connects to the session bus.
pub(crate) async fn connect() -> Result<Connection, Failure> {
    Connection::session().await.map_err(|err| {
        Failure::new(
            Exit::Bus,
            format!("cannot connect to the session bus: {err}"),
        )
    })
}

/// Makes a proxy for the daemon. The proxy reads each property when the command asks.
pub(crate) async fn proxy(connection: &Connection) -> Result<Penumbra1Proxy<'static>, Failure> {
    Ok(Penumbra1Proxy::builder(connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await?)
}

/// Makes a proxy for the standard properties interface of the daemon.
pub(crate) async fn properties(
    connection: &Connection,
) -> Result<PropertiesProxy<'static>, Failure> {
    Ok(PropertiesProxy::builder(connection)
        .destination(BUS_NAME)
        .path(OBJECT_PATH)
        .cache_properties(CacheProperties::No)
        .build()
        .await?)
}
