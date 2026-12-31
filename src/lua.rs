//! Lua host helpers for config loading and task execution.

pub mod config;
mod project;
mod stdlib;

pub(crate) use stdlib::bind_task;

use crate::lua::config::Task;
use mlua::Function;
use std::path::Path;

/// Call a task's Lua function with its fresh `ctx` table.
pub(crate) fn run_task(
    lua: &mlua::Lua,
    task: &Task,
    name: Option<&str>,
    cwd: &Path,
    args: &[String],
) -> mlua::Result<()> {
    let ctx = lua.create_table()?;
    if let Some(name) = name {
        ctx.set("name", name)?;
    }
    ctx.set("cwd", cwd.to_string_lossy().into_owned())?;

    let lua_args = lua.create_table()?;
    for (index, arg) in args.iter().enumerate() {
        lua_args.set(index + 1, arg.as_str())?;
    }
    ctx.set("args", lua_args)?;

    let callback: Function = lua.registry_value(&task.run)?;
    callback.call::<()>(ctx)
}
