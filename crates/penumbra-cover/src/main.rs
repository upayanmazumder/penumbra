//! `penumbra-cover`: shows the album cover of the playing track full screen.
//!
//! It follows the daemon over D-Bus (`docs/spec/dbus.md`) and draws with
//! `penumbra-render::cover`. Only one viewer runs at a time: a second start raises the first
//! one and exits.

mod app;
mod args;
mod bus;
mod keys;
mod monitor;
mod screenshot;
mod state;
mod surface;

use anyhow::Context;
use clap::Parser;
use penumbra_ipc::Penumbra1Proxy;
use tokio::sync::mpsc::{self, UnboundedReceiver};
use zbus::Connection;

use crate::bus::{Claim, Command};
use crate::state::ViewState;

fn main() -> anyhow::Result<()> {
    let args = args::Args::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    if let Some(path) = &args.screenshot {
        return screenshot::run(&runtime, path);
    }
    let connection = runtime
        .block_on(Connection::session())
        .context("cannot connect to the session bus")?;
    let (updates_tx, updates_rx) = mpsc::unbounded_channel();
    if runtime.block_on(bus::claim(&connection, updates_tx.clone()))? == Claim::Raised {
        return Ok(());
    }
    let (state, proxy) = runtime.block_on(async {
        let proxy = Penumbra1Proxy::new(&connection).await?;
        // Listen first so that no change between the reads and the signals gets lost.
        let listener = proxy.clone();
        tokio::spawn(async move {
            if let Err(err) = bus::listen(listener, updates_tx).await {
                eprintln!("penumbra-cover: stopped following the daemon: {err:#}");
            }
        });
        let snapshot = bus::snapshot(&proxy).await.unwrap_or_else(|err| {
            eprintln!("penumbra-cover: cannot read the state of the daemon: {err:#}");
            bus::Snapshot::default()
        });
        let art = bus::load_art(snapshot.track.as_ref()).await;
        let mut state = ViewState::new(bus::palette_or_fallback(&snapshot), snapshot.style);
        state.set_track(snapshot.track, art);
        anyhow::Ok((state, proxy))
    })?;
    let (commands_tx, commands_rx) = mpsc::unbounded_channel();
    runtime.spawn(run_commands(proxy, commands_rx));
    app::run(&runtime, args.windowed, state, updates_rx, commands_tx)
}

/// Sends the commands of the keys to the daemon in order.
async fn run_commands(proxy: Penumbra1Proxy<'static>, mut commands: UnboundedReceiver<Command>) {
    while let Some(command) = commands.recv().await {
        if let Err(err) = bus::execute(&proxy, command).await {
            eprintln!("penumbra-cover: {command:?} failed: {err:#}");
        }
    }
}
