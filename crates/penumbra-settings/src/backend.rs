//! The D-Bus side of the app. One task owns the connection and runs jobs in order.

use futures_util::StreamExt;
use penumbra_core::Config;
use penumbra_ipc::{OutputInfo, Penumbra1Proxy, PluginInfo};
use relm4::Sender;
use tokio::sync::mpsc;
use zbus::DBusError;
use zbus::proxy::CacheProperties;

/// The unit that runs the daemon.
const DAEMON_UNIT: &str = "penumbra.service";

/// The systemd manager on the session bus.
#[zbus::proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
trait Manager {
    fn start_unit(&self, name: &str, mode: &str) -> zbus::Result<zbus::OwnedObjectPath>;
}

/// What the daemon reports when it appears.
#[derive(Debug, Clone, Default)]
pub(crate) struct Snapshot {
    pub(crate) config: Config,
    pub(crate) effects: Vec<String>,
    pub(crate) outputs: Vec<OutputInfo>,
    pub(crate) plugins: Vec<PluginRow>,
    pub(crate) version: String,
}

/// One row of the plugin list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginRow {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) state: String,
}

impl From<(String, String, String)> for PluginRow {
    fn from(wire: (String, String, String)) -> Self {
        match PluginInfo::from_wire(wire.clone()) {
            Some(info) => Self {
                name: info.name,
                kind: info.kind.as_str().to_owned(),
                state: info.state.to_string(),
            },
            None => Self {
                name: wire.0,
                kind: wire.1,
                state: wire.2,
            },
        }
    }
}

/// A job for the D-Bus task.
#[derive(Debug)]
pub(crate) enum Job {
    /// Calls `SetSetting`.
    Set { key: &'static str, value: String },
    /// Starts the daemon unit.
    Start,
}

/// A result from the D-Bus task.
#[derive(Debug)]
pub(crate) enum Event {
    Online(Box<Snapshot>),
    Offline,
    Failed(String),
}

/// Runs the D-Bus task until the job channel closes.
pub(crate) async fn run(mut jobs: mpsc::UnboundedReceiver<Job>, out: Sender<Event>) {
    let connection = match zbus::Connection::session().await {
        Ok(connection) => connection,
        Err(err) => {
            out.emit(Event::Offline);
            out.emit(Event::Failed(format!(
                "Cannot reach the session bus: {err}"
            )));
            return;
        }
    };
    let proxy = match daemon_proxy(&connection).await {
        Ok(proxy) => proxy,
        Err(err) => {
            out.emit(Event::Offline);
            out.emit(Event::Failed(err.to_string()));
            return;
        }
    };
    let mut owners = match proxy.inner().receive_owner_changed().await {
        Ok(stream) => stream,
        Err(err) => {
            out.emit(Event::Failed(err.to_string()));
            return;
        }
    };
    report_presence(&proxy, &out).await;
    loop {
        tokio::select! {
            owner = owners.next() => match owner {
                Some(Some(_)) => report_presence(&proxy, &out).await,
                Some(None) => out.emit(Event::Offline),
                None => return,
            },
            job = jobs.recv() => match job {
                Some(job) => run_job(&connection, &proxy, job, &out).await,
                None => return,
            },
        }
    }
}

async fn daemon_proxy(connection: &zbus::Connection) -> zbus::Result<Penumbra1Proxy<'static>> {
    Penumbra1Proxy::builder(connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn run_job(
    connection: &zbus::Connection,
    proxy: &Penumbra1Proxy<'_>,
    job: Job,
    out: &Sender<Event>,
) {
    match job {
        Job::Set { key, value } => {
            if let Err(err) = proxy.set_setting(key, &value).await {
                out.emit(Event::Failed(format!(
                    "Cannot set {key}: {}",
                    describe(&err)
                )));
                report_presence(proxy, out).await;
            }
        }
        Job::Start => {
            if let Err(err) = start_daemon(connection).await {
                out.emit(Event::Failed(format!("Cannot start penumbrad: {err}")));
            }
        }
    }
}

async fn start_daemon(connection: &zbus::Connection) -> zbus::Result<()> {
    ManagerProxy::new(connection)
        .await?
        .start_unit(DAEMON_UNIT, "replace")
        .await?;
    Ok(())
}

async fn report_presence(proxy: &Penumbra1Proxy<'_>, out: &Sender<Event>) {
    match read_snapshot(proxy).await {
        Ok(snapshot) => out.emit(Event::Online(Box::new(snapshot))),
        Err(err) if is_absent(&err) => out.emit(Event::Offline),
        Err(err) => {
            out.emit(Event::Offline);
            out.emit(Event::Failed(describe(&err)));
        }
    }
}

async fn read_snapshot(
    proxy: &Penumbra1Proxy<'_>,
) -> Result<Snapshot, penumbra_ipc::PenumbraError> {
    let text = proxy.get_config().await?;
    let config = Config::from_toml_str(&text).map_err(penumbra_ipc::PenumbraError::config)?;
    let effects = proxy
        .list_effects()
        .await?
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let outputs = proxy
        .list_outputs()
        .await?
        .into_iter()
        .map(OutputInfo::from)
        .collect();
    let plugins = proxy
        .list_plugins()
        .await?
        .into_iter()
        .map(PluginRow::from)
        .collect();
    let version = proxy.version().await.unwrap_or_default();
    Ok(Snapshot {
        config,
        effects,
        outputs,
        plugins,
        version,
    })
}

/// Returns whether an error means that nobody owns the daemon name.
fn is_absent(err: &penumbra_ipc::PenumbraError) -> bool {
    matches!(
        err.name().as_str(),
        "org.freedesktop.DBus.Error.ServiceUnknown" | "org.freedesktop.DBus.Error.NameHasNoOwner"
    )
}

/// Returns the message of an error without the D-Bus error name.
fn describe(err: &penumbra_ipc::PenumbraError) -> String {
    err.description()
        .map_or_else(|| err.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests;
