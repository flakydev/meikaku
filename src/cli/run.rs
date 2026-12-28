use anyhow::{Result, anyhow};
use std::path::Path;
use std::process::Command;

/// Execute shell script with inherited stdio
pub fn run_script(cwd: &Path, path_to_script: impl AsRef<Path>, arg: &[String]) -> Result<()> {
    let path = path_to_script.as_ref().with_extension("nu");
    Command::new(&path).current_dir(cwd).args(arg).spawn()?;
    Ok(())
}
/// Execute shell command with inherited stdio
pub fn run_command(cwd: &Path, cmd: &str) -> Result<()> {
    let parts = shell_words::split(cmd).map_err(|e| anyhow!("Failed to parse command: {e}"))?;
    let Some((program, args)) = parts.split_first() else {
        return Ok(());
    };
    Command::new(program).current_dir(cwd).args(args).spawn()?;
    Ok(())
}
