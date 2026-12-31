//! Task-time Lua bindings for the `std` namespace.

use super::config::Config;
use crate::cli::Cli;
use mlua::Table;
use std::path::PathBuf;
use std::rc::Rc;
use tokio::runtime::Handle;

/// Add `std.run`, `std.script`, and `std.sync` for a task running in `cwd`.
///
/// Each closure captures the values it needs directly; no shared state.
pub(crate) fn bind_task(
    lua: &mlua::Lua,
    config: Rc<Config>,
    cwd: PathBuf,
    handle: Handle,
) -> mlua::Result<()> {
    // `std.import` already created this table during config loading.
    let table: Table = lua.globals().get("std")?;
    let run_cwd = cwd.clone();

    table.set(
        "run",
        lua.create_function(move |_, argv: Table| {
            let argv = argv
                .sequence_values::<String>()
                .collect::<mlua::Result<Vec<_>>>()?;
            Cli::run_command(&run_cwd, &argv)
                .map_err(|err| mlua::Error::RuntimeError(format!("{err:#}")))?;
            Ok(())
        })?,
    )?;

    table.set(
        "script",
        lua.create_function(move |_, (path, args): (String, Option<Table>)| {
            let args = match args {
                Some(args) => args
                    .sequence_values::<String>()
                    .collect::<mlua::Result<Vec<_>>>()?,
                None => Vec::new(),
            };
            Cli::run_script(&cwd, &path, &args)
                .map_err(|error| mlua::Error::RuntimeError(format!("{error:#}")))?;
            Ok(())
        })?,
    )?;

    table.set(
        "sync",
        lua.create_function(
            move |_, (projects, concurrency, upgrade): (Table, usize, Option<bool>)| {
                let names = projects
                    .sequence_values::<String>()
                    .collect::<mlua::Result<Vec<_>>>()?;
                handle
                    .block_on(config.sync_projects(&names, concurrency, upgrade.unwrap_or(false)))
                    .map_err(|error| mlua::Error::RuntimeError(format!("{error:#}")))?;
                Ok(())
            },
        )?,
    )?;

    Ok(())
}
