//! Project configuration and Git checkout operations.

use crate::diag::{log, warn, wrap_green, wrap_yellow};
use anyhow::{Context, Result, bail};
use mlua::RegistryKey;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// A managed Git checkout and the tasks bound to it.
pub struct Project {
    /// Remote URL used by `git clone`.
    pub(crate) url: String,
    /// Base directory containing the checkout.
    pub(crate) at: String,
    /// Branch expected on `origin`.
    pub(crate) branch: String,
    /// Optional opt-out from fetching an existing checkout.
    pub(crate) sync: Option<bool>,
    /// Tasks declared with `meikaku.task({ "this-project", ... }, name, spec)`.
    pub(crate) tasks: BTreeMap<String, Task>,
}

/// A Lua task callback.
///
/// Lives in either `Config::global_tasks` or `Project::tasks`.
pub struct Task {
    /// Registry key for the task's `run(ctx)` function.
    pub(crate) run: RegistryKey,
}

impl Project {
    /// Resolve the project checkout path `<at>/<name>`, expanding `~` and variables.
    ///
    /// Relative `at` values are anchored at the meikaku config directory.
    pub(crate) fn project_path(&self, name: &str) -> Result<PathBuf> {
        Ok(crate::config::resolve_config_path(&self.at)?.join(name))
    }

    /// Append git error output to `meikaku.log` in the current directory.
    fn append_log(data: impl AsRef<[u8]>) -> Result<()> {
        let path = std::env::current_dir()
            .context("Cannot determine current directory.")?
            .join("meikaku.log");

        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        file.write_all(data.as_ref())?;
        Ok(())
    }

    /// Run a Git command, with a consistent error when Git cannot be spawned.
    async fn run_git(mut command: Command) -> Result<std::process::Output> {
        command.output().await.with_context(|| {
            format!(
                "Failed to spawn {} — is it installed and on PATH?",
                wrap_yellow("git")
            )
        })
    }

    /// Clone the project into `path`, logging stderr on failure.
    async fn clone(&self, name: &str, path: &Path) -> Result<()> {
        let mut command = Command::new("git");
        command.args(["clone", self.url.as_str()]).arg(path);
        let output = Self::run_git(command).await?;
        if !output.status.success() {
            Self::append_log(&output.stderr)?;
            bail!("{}", wrap_yellow(name));
        }
        Ok(())
    }

    /// Ensure the project checkout exists, cloning it when missing.
    ///
    /// Returns `Ok(true)` when a new clone was created and `Ok(false)` when
    /// an existing Git checkout was found.
    pub(crate) async fn clone_if_missing(&self, name: &str) -> Result<bool> {
        let path = self.project_path(name)?;

        if path.exists() {
            // The directory may exist but not be a usable checkout.
            let mut command = Command::new("git");
            command.current_dir(&path).args(["rev-parse", "--git-dir"]);
            let output = Self::run_git(command).await?;

            if !output.status.success() {
                bail!("{} is not a Git checkout!", wrap_yellow(path.display()));
            }
            return Ok(false);
        }
        self.clone(name, &path).await?;
        log!(
            "{} {}",
            wrap_green("Successfully cloned project"),
            wrap_yellow(name)
        );
        Ok(true)
    }

    /// Fetch the configured branch so `origin/<branch>` is current.
    ///
    /// This updates remote-tracking refs only; it does not touch the working
    /// tree. Skips with a warning when `sync = false`. Fails if the branch is
    /// not present on `origin`.
    pub(crate) async fn fetch(&self, name: &str) -> Result<()> {
        if let Some(sync_mode) = self.sync
            && !sync_mode
        {
            warn!("Project {} was not synced.", wrap_yellow(name));
            return Ok(());
        }
        let path = self.project_path(name)?;

        let mut command = Command::new("git");
        command
            .current_dir(&path)
            .args(["fetch", "origin", "--prune"]);
        let output = Self::run_git(command).await?;
        if !output.status.success() {
            Self::append_log(&output.stderr)?;
            bail!("{}", wrap_yellow(name));
        }

        let upstream_ref = format!("refs/remotes/origin/{}", self.branch);
        // `git fetch` succeeds even when the configured branch does not exist.
        let mut command = Command::new("git");
        command
            .current_dir(&path)
            .args(["show-ref", "--verify", "--quiet", &upstream_ref]);
        let output = Self::run_git(command).await?;

        if !output.status.success() {
            bail!(
                "Branch {} not found in {} for project {}",
                wrap_yellow(&self.branch),
                wrap_yellow("origin"),
                wrap_yellow(name),
            );
        }
        log!(
            "{} {}",
            wrap_green("Successfully synced project"),
            wrap_yellow(name)
        );
        Ok(())
    }
}
