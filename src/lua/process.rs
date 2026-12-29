//! Lua bindings for `std.process`.

use super::Lua;
use crate::cli::Cli;
use mlua::Table;
use std::path::PathBuf;

impl Lua {
    /// Register `std.process.run` and `std.process.script`.
    pub(super) fn register_process(&self, table: &Table, cwd: PathBuf) -> mlua::Result<()> {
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
        Ok(())
    }
}
