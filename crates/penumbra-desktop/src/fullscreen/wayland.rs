//! The Wayland backend on `zwlr_foreign_toplevel_manager_v1`.
//!
//! Output names come from `wl_output.name` (version 4) or from `xdg-output`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::thread;

use wayland_client::backend::ObjectId;
use wayland_client::globals::{BindError, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as handle, zwlr_foreign_toplevel_manager_v1 as manager,
};

use super::Reporter;
use crate::DesktopError;

const MANAGER: &str = "zwlr_foreign_toplevel_manager_v1";

/// Connects, binds the globals and starts the watcher thread.
pub(super) fn spawn(reporter: Reporter) -> Result<(), DesktopError> {
    let connection = Connection::connect_to_env()
        .map_err(|error| DesktopError::Wayland(format!("connect failed: {error}")))?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)
        .map_err(|error| DesktopError::Wayland(format!("registry failed: {error}")))?;
    let qh = queue.handle();

    let manager = globals
        .bind::<manager::ZwlrForeignToplevelManagerV1, _, _>(&qh, 1..=3, ())
        .map_err(|error| match error {
            BindError::NotPresent => {
                DesktopError::Unsupported(format!("the compositor lacks {MANAGER}"))
            }
            BindError::UnsupportedVersion => {
                DesktopError::Unsupported(format!("the compositor has an old {MANAGER}"))
            }
        })?;

    let mut state = State {
        xdg_manager: globals
            .bind::<zxdg_output_manager_v1::ZxdgOutputManagerV1, _, _>(&qh, 2..=3, ())
            .ok(),
        ..State::default()
    };
    for global in globals.contents().clone_list() {
        if global.interface == wl_output::WlOutput::interface().name {
            state.bind_output(globals.registry(), global.name, global.version, &qh);
        }
    }
    // The first roundtrip delivers the output names and the toplevels. The second delivers
    // the toplevel details.
    for _ in 0..2 {
        queue
            .roundtrip(&mut state)
            .map_err(|error| DesktopError::Wayland(format!("roundtrip failed: {error}")))?;
    }

    thread::Builder::new()
        .name("penumbra-fullscreen".into())
        .spawn(move || run(&connection, &manager, queue, state, reporter))?;
    Ok(())
}

fn run(
    _connection: &Connection,
    _manager: &manager::ZwlrForeignToplevelManagerV1,
    mut queue: EventQueue<State>,
    mut state: State,
    mut reporter: Reporter,
) {
    state.dirty = false;
    if !reporter.publish(state.current()) {
        return;
    }
    while !state.finished {
        if queue.blocking_dispatch(&mut state).is_err() {
            return;
        }
        if state.dirty {
            state.dirty = false;
            if !reporter.publish(state.current()) {
                return;
            }
        }
    }
}

#[derive(Debug)]
struct Output {
    proxy: wl_output::WlOutput,
    name: Option<String>,
}

#[derive(Debug, Default)]
struct Toplevel {
    outputs: HashSet<ObjectId>,
    fullscreen: bool,
}

#[derive(Debug, Default)]
struct State {
    /// Outputs by their registry global name.
    outputs: HashMap<u32, Output>,
    toplevels: HashMap<ObjectId, Toplevel>,
    xdg_manager: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1>,
    dirty: bool,
    finished: bool,
}

impl State {
    fn bind_output(
        &mut self,
        registry: &wl_registry::WlRegistry,
        global: u32,
        version: u32,
        qh: &QueueHandle<Self>,
    ) {
        let proxy = registry.bind::<wl_output::WlOutput, _, _>(global, version.min(4), qh, global);
        if let Some(xdg_manager) = &self.xdg_manager {
            xdg_manager.get_xdg_output(&proxy, qh, global);
        }
        self.outputs.insert(global, Output { proxy, name: None });
    }

    fn set_name(&mut self, global: u32, name: String, preferred: bool) {
        if let Some(output) = self.outputs.get_mut(&global)
            && (preferred || output.name.is_none())
        {
            output.name = Some(name);
            self.dirty = true;
        }
    }

    /// Returns the fullscreen state of every named output.
    fn current(&self) -> BTreeMap<String, bool> {
        self.outputs
            .values()
            .filter_map(|output| {
                let name = output.name.clone()?;
                let id = output.proxy.id();
                let fullscreen = self
                    .toplevels
                    .values()
                    .any(|toplevel| toplevel.fullscreen && toplevel.outputs.contains(&id));
                Some((name, fullscreen))
            })
            .collect()
    }
}

/// Reads the state array of a toplevel. A minimized window does not cover its output.
fn shows_fullscreen(raw: &[u8]) -> bool {
    let mut fullscreen = false;
    let mut minimized = false;
    for chunk in raw.chunks_exact(4) {
        let Ok(bytes) = <[u8; 4]>::try_from(chunk) else {
            continue;
        };
        let value = u32::from_ne_bytes(bytes);
        if value == handle::State::Fullscreen as u32 {
            fullscreen = true;
        } else if value == handle::State::Minimized as u32 {
            minimized = true;
        }
    }
    fullscreen && !minimized
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == wl_output::WlOutput::interface().name => {
                state.bind_output(registry, name, version, qh);
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(output) = state.outputs.remove(&name) {
                    if output.proxy.version() >= 3 {
                        output.proxy.release();
                    }
                    state.dirty = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            state.set_name(*global, name, true);
        }
    }
}

impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &zxdg_output_manager_v1::ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_output_v1::Event::Name { name } = event {
            state.set_name(*global, name, false);
        }
    }
}

impl Dispatch<manager::ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &manager::ZwlrForeignToplevelManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            manager::Event::Toplevel { toplevel } => {
                state.toplevels.insert(toplevel.id(), Toplevel::default());
            }
            manager::Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(State, manager::ZwlrForeignToplevelManagerV1, [
        manager::EVT_TOPLEVEL_OPCODE => (handle::ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<handle::ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &handle::ZwlrForeignToplevelHandleV1,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = proxy.id();
        match event {
            handle::Event::OutputEnter { output } => {
                state
                    .toplevels
                    .entry(id)
                    .or_default()
                    .outputs
                    .insert(output.id());
            }
            handle::Event::OutputLeave { output } => {
                if let Some(toplevel) = state.toplevels.get_mut(&id) {
                    toplevel.outputs.remove(&output.id());
                }
            }
            handle::Event::State { state: raw } => {
                state.toplevels.entry(id).or_default().fullscreen = shows_fullscreen(&raw);
            }
            handle::Event::Done => state.dirty = true,
            handle::Event::Closed => {
                state.toplevels.remove(&id);
                proxy.destroy();
                state.dirty = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::shows_fullscreen;

    fn states(values: &[u32]) -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_ne_bytes())
            .collect()
    }

    #[rstest]
    #[case(&[], false)]
    #[case(&[3], true)]
    #[case(&[2, 3], true)]
    #[case(&[0, 2], false)]
    #[case(&[3, 1], false)]
    #[case(&[1], false)]
    fn reads_the_state_array(#[case] values: &[u32], #[case] expected: bool) {
        assert_eq!(shows_fullscreen(&states(values)), expected);
    }

    #[test]
    fn ignores_a_trailing_partial_entry() {
        let mut raw = states(&[3]);
        raw.push(1);
        assert!(shows_fullscreen(&raw));
    }
}
