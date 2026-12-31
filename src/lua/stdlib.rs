//! Lua bindings for process execution.

use super::Lua;
use super::config::Config;
use crate::cli::Cli;
use mlua::Table;
use std::path::PathBuf;
use std::rc::Rc;
use tokio::runtime::Handle;

impl Lua {
    /// Register `std.run` and `std.script`.
    pub(super) fn register_std(
        &self,
        table: &Table,
        cwd: PathBuf,
        config: Rc<Config>,
        handle: Handle,
    ) -> mlua::Result<()> {
        let run_cwd = cwd.clone();

        table.set(
            "run",
            self.0.create_function(move |_, argv: Table| {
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
            self.0
                .create_function(move |_, (path, args): (String, Option<Table>)| {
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
            self.0.create_function(
                move |_, (projects, concurrency, upgrade): (Table, usize, Option<bool>)| {
                    let names = projects
                        .sequence_values::<String>()
                        .collect::<mlua::Result<Vec<_>>>()?;
                    handle
                        .block_on(config.sync_projects(
                            &names,
                            concurrency,
                            upgrade.unwrap_or(false),
                        ))
                        .map_err(|error| mlua::Error::RuntimeError(format!("{error:#}")))?;
                    Ok(())
                },
            )?,
        )?;

        Ok(())
    }
}
