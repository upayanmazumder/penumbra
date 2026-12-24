//! Lua plugins in a limited Lua 5.4 state.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{
    FromLuaMulti, Function, HookTriggers, IntoLuaMulti, Lua, LuaOptions, StdLib, Table, Value,
    VmState,
};
use penumbra_core::{Event, Palette, PlaybackStatus, Track};

use crate::error::PluginError;
use crate::host::{Host, parse_palette};

/// The memory limit of one Lua state.
pub(crate) const MEMORY_LIMIT: usize = 16 * 1024 * 1024;
/// The instruction count between two budget checks.
pub(crate) const HOOK_INTERVAL: u32 = 10_000;
/// Globals of the base library that reach files or load bytecode.
const REMOVED_GLOBALS: [&str; 3] = ["dofile", "loadfile", "load"];

/// The time budget of the running call.
#[derive(Debug)]
struct Budget {
    base: Instant,
    /// Nanoseconds after `base`. `u64::MAX` means no call runs.
    deadline: AtomicU64,
    exceeded: AtomicBool,
}

impl Budget {
    fn arm(&self, budget: Duration) {
        let end = self.base.elapsed().saturating_add(budget).as_nanos();
        self.deadline.store(
            u64::try_from(end).unwrap_or(u64::MAX - 1),
            Ordering::Relaxed,
        );
        self.exceeded.store(false, Ordering::Relaxed);
    }

    fn disarm(&self) {
        self.deadline.store(u64::MAX, Ordering::Relaxed);
    }

    fn check(&self) -> bool {
        let now = u64::try_from(self.base.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let over = now > self.deadline.load(Ordering::Relaxed);
        if over {
            self.exceeded.store(true, Ordering::Relaxed);
        }
        over
    }
}

/// One loaded Lua plugin.
#[derive(Debug)]
pub(crate) struct LuaPlugin {
    lua: Lua,
    module: Table,
    budget: Arc<Budget>,
    call_budget: Duration,
}

impl LuaPlugin {
    /// Runs the file and keeps the table it returns.
    pub(crate) fn load(
        path: &Path,
        host: Host,
        call_budget: Duration,
    ) -> Result<Self, PluginError> {
        let source =
            std::fs::read_to_string(path).map_err(|err| PluginError::Io(err.to_string()))?;
        let budget = Arc::new(Budget {
            base: Instant::now(),
            deadline: AtomicU64::new(u64::MAX),
            exceeded: AtomicBool::new(false),
        });
        let lua = new_state(&host, &budget).map_err(runtime)?;
        let chunk = lua
            .load(source)
            .set_name(format!("@{}", path.display()))
            .set_mode(ChunkMode::Text);
        budget.arm(call_budget);
        let result = chunk.eval::<Value>();
        budget.disarm();
        let module = match result.map_err(|err| classify(&budget, &err))? {
            Value::Table(module) => module,
            other => {
                let kind = other.type_name();
                return Err(PluginError::BadReturn(format!(
                    "expected a table, got {kind}"
                )));
            }
        };
        Ok(Self {
            lua,
            module,
            budget,
            call_budget,
        })
    }

    /// Calls `on_track`, `on_playback` or `on_beat`. Other events call nothing.
    pub(crate) fn on_event(&self, event: &Event) -> Result<(), PluginError> {
        match event {
            Event::TrackChanged(track) => {
                let value = match track {
                    Some(track) => Value::Table(track_table(&self.lua, track).map_err(runtime)?),
                    None => Value::Nil,
                };
                self.call::<()>("on_track", value).map(drop)
            }
            Event::PlaybackChanged(status) => self
                .call::<()>("on_playback", status_str(*status))
                .map(drop),
            Event::Beat(strength) => self.call::<()>("on_beat", *strength).map(drop),
            _ => Ok(()),
        }
    }

    /// Calls `on_palette`. `None` keeps the palette.
    pub(crate) fn on_palette(&self, palette: Palette) -> Result<Option<Palette>, PluginError> {
        let arg = palette_table(&self.lua, palette).map_err(runtime)?;
        match self.call::<Value>("on_palette", arg)? {
            None | Some(Value::Nil) => Ok(None),
            Some(Value::Table(table)) => read_palette(&table).map(Some),
            Some(other) => Err(PluginError::BadReturn(format!(
                "on_palette returned {}",
                other.type_name()
            ))),
        }
    }

    /// Calls a module function under the budget. A missing function returns `None`.
    fn call<R: FromLuaMulti>(
        &self,
        name: &str,
        args: impl IntoLuaMulti,
    ) -> Result<Option<R>, PluginError> {
        let function = match self.module.get::<Value>(name).map_err(runtime)? {
            Value::Function(function) => function,
            Value::Nil => return Ok(None),
            other => {
                let kind = other.type_name();
                return Err(PluginError::BadReturn(format!("{name} is a {kind}")));
            }
        };
        self.budget.arm(self.call_budget);
        let result = Function::call::<R>(&function, args);
        self.budget.disarm();
        result.map(Some).map_err(|err| classify(&self.budget, &err))
    }
}

/// Makes a state with the limited stdlib, the API, the budget hook and the memory limit.
fn new_state(host: &Host, budget: &Arc<Budget>) -> mlua::Result<Lua> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    install_api(&lua, host)?;
    let budget = Arc::clone(budget);
    let triggers = HookTriggers::new().every_nth_instruction(HOOK_INTERVAL);
    lua.set_hook(triggers, move |_, _| {
        if budget.check() {
            Err(mlua::Error::runtime("call budget exceeded"))
        } else {
            Ok(VmState::Continue)
        }
    })?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    Ok(lua)
}

fn install_api(lua: &Lua, host: &Host) -> mlua::Result<()> {
    let globals = lua.globals();
    for name in REMOVED_GLOBALS {
        globals.set(name, Value::Nil)?;
    }
    let api = lua.create_table()?;
    add(lua, &api, host, "log", |h, msg: String| {
        h.log(&msg);
        Ok(())
    })?;
    add(
        lua,
        &api,
        host,
        "set_palette",
        |h, (a, b): (String, String)| {
            h.set_palette(parse_palette(&a, &b).map_err(mlua::Error::runtime)?);
            Ok(())
        },
    )?;
    add(lua, &api, host, "clear_palette", |h, ()| {
        h.clear_palette();
        Ok(())
    })?;
    add(lua, &api, host, "set_effect", |h, name: String| {
        h.set_effect(&name).map_err(mlua::Error::runtime)
    })?;
    add(lua, &api, host, "set_enabled", |h, on: bool| {
        h.set_enabled(on);
        Ok(())
    })?;
    add(
        lua,
        &api,
        host,
        "set_setting",
        |h, (key, value): (String, String)| {
            Ok(match h.set_setting(&key, &value) {
                Ok(()) => (true, None),
                Err(err) => (false, Some(err)),
            })
        },
    )?;
    globals.set("print", api.get::<Function>("log")?)?;
    globals.set("penumbra", api)
}

/// Adds one host function to the `penumbra` table.
fn add<A, R, F>(lua: &Lua, api: &Table, host: &Host, name: &str, f: F) -> mlua::Result<()>
where
    A: FromLuaMulti,
    R: IntoLuaMulti,
    F: Fn(&Host, A) -> mlua::Result<R> + Send + 'static,
{
    let host = host.clone();
    api.set(name, lua.create_function(move |_, args: A| f(&host, args))?)
}

fn status_str(status: PlaybackStatus) -> &'static str {
    status.as_str()
}

fn track_table(lua: &Lua, track: &Track) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("title", track.title.as_str())?;
    table.set(
        "artists",
        lua.create_sequence_from(track.artists.iter().map(String::as_str))?,
    )?;
    table.set("album", track.album.as_str())?;
    table.set("art_url", track.art_url.as_deref())?;
    let length = track
        .length
        .map(|d| i64::try_from(d.as_micros()).unwrap_or(i64::MAX));
    table.set("length_us", length)?;
    table.set("player", track.player.0.as_str())?;
    Ok(table)
}

fn palette_table(lua: &Lua, palette: Palette) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("primary", palette.primary.to_string())?;
    table.set("secondary", palette.secondary.to_string())?;
    Ok(table)
}

fn read_palette(table: &Table) -> Result<Palette, PluginError> {
    let field = |key: &str| {
        table
            .get::<String>(key)
            .map_err(|err| PluginError::BadReturn(format!("palette.{key}: {err}")))
    };
    parse_palette(&field("primary")?, &field("secondary")?).map_err(PluginError::BadReturn)
}

fn runtime(err: mlua::Error) -> PluginError {
    PluginError::Runtime(err.to_string())
}

/// Maps a Lua error to the budget, memory or runtime failure.
fn classify(budget: &Budget, err: &mlua::Error) -> PluginError {
    if budget.exceeded.load(Ordering::Relaxed) {
        return PluginError::Budget;
    }
    if is_memory_error(err) {
        return PluginError::Memory;
    }
    PluginError::Runtime(err.to_string())
}

fn is_memory_error(err: &mlua::Error) -> bool {
    match err {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError { cause, .. } => is_memory_error(cause),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
