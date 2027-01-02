//! Lua task context, task-time `std` bindings, and process execution.

use crate::config::Config;
use crate::diag::wrap_yellow;
use crate::lua_helper::{set_function, string_list};
use crate::project::Task;
use anyhow::{Result, bail};
use mlua::{Function, Table};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use tokio::runtime::Handle;

/// Add `std.run`, `std.script`, and `std.sync` for a task running in `cwd`.
///
/// Config loading already created the `std` table with `exists` and `import`.
/// Each closure captures the values it needs directly; no shared state.
pub fn bind_task(
    lua: &mlua::Lua,
    config: Rc<Config>,
    cwd: PathBuf,
    handle: Handle,
) -> mlua::Result<()> {
    let std_table: Table = lua.globals().get("std")?;
    let run_cwd = cwd.clone();

    set_function(lua, &std_table, "run", move |_, argv: Table| {
        let argv = string_list(&argv)?;
        run_command(&run_cwd, &argv)
            .map_err(|err| mlua::Error::RuntimeError(format!("{err:#}")))?;
        Ok(())
    })?;

    set_function(
        lua,
        &std_table,
        "script",
        move |_, (path, args): (String, Option<Table>)| {
            let args = match args {
                Some(args) => string_list(&args)?,
                None => Vec::new(),
            };
            run_script(&cwd, &path, &args)
                .map_err(|error| mlua::Error::RuntimeError(format!("{error:#}")))?;
            Ok(())
        },
    )?;

    set_function(
        lua,
        &std_table,
        "sync",
        move |_, (projects, concurrency, upgrade): (Table, usize, Option<bool>)| {
            let names = string_list(&projects)?;
            handle
                .block_on(config.sync_projects(&names, concurrency, upgrade.unwrap_or(false)))
                .map_err(|error| mlua::Error::RuntimeError(format!("{error:#}")))?;
            Ok(())
        },
    )?;

    Ok(())
}

/// Call a task's Lua function with its fresh `ctx` table.
pub fn run_task(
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

/// Execute a program directly with inherited stdio.
///
/// `argv[0]` is the program name and the remaining entries are passed as
/// arguments without a shell. Empty `argv` is a no-op.
fn run_command(cwd: &Path, argv: &[String]) -> Result<()> {
    let Some((program, program_args)) = argv.split_first() else {
        return Ok(());
    };
    let label = if program_args.is_empty() {
        program.clone()
    } else {
        format!("{program} {}", program_args.join(" "))
    };
    run_process(cwd, Path::new(program), program_args, &label)
}

/// Execute a script relative to `cwd` with inherited stdio.
///
/// Absolute script paths are used as-is. A non-zero exit status becomes an
/// error containing the script path and exit code.
fn run_script(cwd: &Path, script: &str, args: &[String]) -> Result<()> {
    let raw = Path::new(script);
    let path = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        cwd.join(raw)
    };
    run_process(cwd, &path, args, script)
}

/// Execute a program with inherited stdio, reporting `label` on failure.
fn run_process(cwd: &Path, program: &Path, args: &[String], label: &str) -> Result<()> {
    let status = Command::new(program).current_dir(cwd).args(args).status()?;
    if !status.success() {
        bail!(
            "Failed to execute {}, exited with code: {}",
            wrap_yellow(label),
            wrap_yellow(status.code().unwrap_or(1))
        );
    }
    Ok(())
}
