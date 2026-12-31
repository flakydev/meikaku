//! Direct process execution used by the Lua `std.run` and `std.script` APIs.

use super::Cli;
use crate::diag::wrap_yellow;
use anyhow::{Result, bail};
use std::path::Path;
use std::process::Command;

impl Cli {
    /// Execute a program directly with inherited stdio.
    ///
    /// `argv[0]` is the program name and the remaining entries are passed as
    /// arguments without a shell. Empty `argv` is a no-op.
    pub(crate) fn run_command(cwd: &Path, argv: &[String]) -> Result<()> {
        let Some((program, program_args)) = argv.split_first() else {
            return Ok(());
        };
        let status = Command::new(program)
            .current_dir(cwd)
            .args(program_args)
            .status()?;
        if !status.success() {
            bail!(
                "Failed to execute {}, exited with code: {}",
                wrap_yellow(format!("{} {}", program, program_args.join(" "))),
                wrap_yellow(status.code().unwrap_or(1))
            )
        }
        Ok(())
    }

    /// Execute a script relative to `cwd` with inherited stdio.
    ///
    /// Absolute script paths are used as-is. A non-zero exit status becomes an
    /// error containing the script path and exit code.
    pub(crate) fn run_script(cwd: &Path, script: &str, args: &[String]) -> Result<()> {
        let raw = Path::new(script);
        let path = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            cwd.join(raw)
        };
        let status = Command::new(&path).current_dir(cwd).args(args).status()?;
        if !status.success() {
            bail!(
                "Failed to execute {}, exited with code: {}",
                wrap_yellow(script),
                wrap_yellow(status.code().unwrap_or(1))
            )
        }
        Ok(())
    }
}
