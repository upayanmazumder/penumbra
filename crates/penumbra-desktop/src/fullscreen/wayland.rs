//! The Wayland backend on `zwlr_foreign_toplevel_manager_v1`.
//!
//! Output names come from `wl_output.name` (version 4) or from `xdg-output`.
//!
//! The outputs are bound before the toplevel manager. A compositor sends `output_enter` for
//! each toplevel when the manager is bound, and it can only name outputs that the client has
//! bound. A compositor may skip `output_enter` for an output that the client binds later.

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
    // This roundtrip makes the compositor create the outputs before it sends any toplevel.
    roundtrip(&mut queue, &mut state)?;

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
    // The first roundtrip delivers the toplevels. The second delivers their details.
    for _ in 0..2 {
        roundtrip(&mut queue, &mut state)?;
    }

    thread::Builder::new()
        .name("penumbra-fullscreen".into())
        .spawn(move || run(&connection, &manager, queue, state, reporter))?;
    Ok(())
}

fn roundtrip(queue: &mut EventQueue<State>, state: &mut State) -> Result<(), DesktopError> {
    queue
        .roundtrip(state)
        .map(|_| ())
        .map_err(|error| DesktopError::Wayland(format!("roundtrip failed: {error}")))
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

#[derive(Debug, Default)]
struct Toplevel {
    /// The registry global names of the outputs that the toplevel entered.
    outputs: HashSet<u32>,
    fullscreen: bool,
}

#[derive(Debug, Default)]
struct State {
    /// Output names by registry global name. A name is `None` until the compositor sends it.
    outputs: HashMap<u32, Option<String>>,
    proxies: HashMap<u32, wl_output::WlOutput>,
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
        self.outputs.insert(global, None);
        self.proxies.insert(global, proxy);
    }

    fn remove_output(&mut self, global: u32) {
        if let Some(proxy) = self.proxies.remove(&global)
            && proxy.version() >= 3
        {
            proxy.release();
        }
        if self.outputs.remove(&global).is_some() {
            self.dirty = true;
        }
    }

    fn set_name(&mut self, global: u32, name: String, preferred: bool) {
        if let Some(slot) = self.outputs.get_mut(&global)
            && (preferred || slot.is_none())
        {
            *slot = Some(name);
            self.dirty = true;
        }
    }

    /// Returns the fullscreen state of every named output.
    fn current(&self) -> BTreeMap<String, bool> {
        self.outputs
            .iter()
            .filter_map(|(global, name)| {
                let name = name.clone()?;
                let fullscreen = self
                    .toplevels
                    .values()
                    .any(|toplevel| toplevel.fullscreen && self.covers(toplevel, *global));
                Some((name, fullscreen))
            })
            .collect()
    }

    /// Tells whether a toplevel is on an output.
    ///
    /// A toplevel that entered an output before the client bound it lists no known output.
    /// With a single output it can only be on that output.
    fn covers(&self, toplevel: &Toplevel, global: u32) -> bool {
        if toplevel.outputs.contains(&global) {
            return true;
        }
        let lists_known = toplevel
            .outputs
            .iter()
            .any(|output| self.outputs.contains_key(output));
        !lists_known && self.outputs.len() == 1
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
            wl_registry::Event::GlobalRemove { name } => state.remove_output(name),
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
                if let Some(global) = output.data::<u32>() {
                    state
                        .toplevels
                        .entry(id)
                        .or_default()
                        .outputs
                        .insert(*global);
                }
            }
            handle::Event::OutputLeave { output } => {
                if let (Some(toplevel), Some(global)) =
                    (state.toplevels.get_mut(&id), output.data::<u32>())
                {
                    toplevel.outputs.remove(global);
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
    use std::collections::{BTreeMap, HashSet};

    use rstest::rstest;
    use wayland_client::backend::ObjectId;

    use super::{State, Toplevel, shows_fullscreen};

    fn state(outputs: &[(u32, &str)], toplevel: Option<(&[u32], bool)>) -> State {
        let mut state = State::default();
        for (global, name) in outputs {
            state.outputs.insert(*global, Some((*name).to_owned()));
        }
        if let Some((entered, fullscreen)) = toplevel {
            let toplevel = Toplevel {
                outputs: entered.iter().copied().collect::<HashSet<_>>(),
                fullscreen,
            };
            state.toplevels.insert(ObjectId::null(), toplevel);
        }
        state
    }

    fn report(entries: &[(&str, bool)]) -> BTreeMap<String, bool> {
        entries
            .iter()
            .map(|(name, fullscreen)| ((*name).to_owned(), *fullscreen))
            .collect()
    }

    #[rstest]
    #[case::no_toplevel(&[(5, "eDP-1")], None, &[("eDP-1", false)])]
    #[case::entered(&[(5, "eDP-1")], Some((&[5][..], true)), &[("eDP-1", true)])]
    #[case::not_fullscreen(&[(5, "eDP-1")], Some((&[5][..], false)), &[("eDP-1", false)])]
    #[case::single_output_fallback(&[(5, "eDP-1")], Some((&[][..], true)), &[("eDP-1", true)])]
    #[case::stale_output_fallback(&[(5, "eDP-1")], Some((&[9][..], true)), &[("eDP-1", true)])]
    #[case::two_outputs_no_fallback(
        &[(5, "eDP-1"), (6, "HDMI-A-1")],
        Some((&[][..], true)),
        &[("eDP-1", false), ("HDMI-A-1", false)],
    )]
    #[case::two_outputs_entered(
        &[(5, "eDP-1"), (6, "HDMI-A-1")],
        Some((&[6][..], true)),
        &[("eDP-1", false), ("HDMI-A-1", true)],
    )]
    fn reports_each_output(
        #[case] outputs: &[(u32, &str)],
        #[case] toplevel: Option<(&[u32], bool)>,
        #[case] expected: &[(&str, bool)],
    ) {
        assert_eq!(state(outputs, toplevel).current(), report(expected));
    }

    #[test]
    fn skips_an_unnamed_output_and_counts_it_for_the_fallback() {
        let mut state = state(&[(5, "eDP-1")], Some((&[], true)));
        state.outputs.insert(6, None);
        assert_eq!(state.current(), report(&[("eDP-1", false)]));
    }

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
