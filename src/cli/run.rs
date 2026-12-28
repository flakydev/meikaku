use crate::colors::wrap_yellow;
use anyhow::{Result, anyhow, bail};
use std::path::Path;
use std::process::Command;

/// Execute shell script with inherited stdio
pub fn run_script(cwd: &Path, path_to_script: impl AsRef<Path>, arg: &[String]) -> Result<()> {
    let path = Path::new(".").join(path_to_script.as_ref());
    let status = Command::new(&path).current_dir(cwd).args(arg).status()?;
    if !status.success() {
        bail!(
            "Failed to execute {}, exited with code: {}",
            wrap_yellow(path.strip_prefix(".")?.display()),
            wrap_yellow(status.code().unwrap_or(1))
        )
    }
    Ok(())
}
/// Execute shell command with inherited stdio
pub fn run_command(cwd: &Path, cmd: &str) -> Result<()> {
    let parts = shell_words::split(cmd).map_err(|e| anyhow!("Failed to parse command: {e}"))?;
    let Some((program, args)) = parts.split_first() else {
        return Ok(());
    };
    let status = Command::new(program).current_dir(cwd).args(args).status()?;
    if !status.success() {
        bail!(
            "Failed to execute {}, exited with code: {}",
            wrap_yellow(format!("{} {}", program, args.join(" "))),
            wrap_yellow(status.code().unwrap_or(1))
        )
    }
    Ok(())
}
