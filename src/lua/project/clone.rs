//! Git clone and fetch operations for projects.

use super::Project;
use crate::diag::{log, warn, wrap_green, wrap_yellow};
use crate::lua::config::Config;
use anyhow::{Context, Result, anyhow, bail};
use futures::stream::{self, StreamExt};
use std::io::Write;
use std::path::Path;
use tokio::process::Command;

impl Project {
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

    /// Clone the project into `path`, logging stderr on failure.
    async fn clone(&self, name: &str, path: &Path) -> Result<()> {
        let cmd = Command::new("git")
            .args(["clone", self.url.as_str()])
            .args([path])
            .output()
            .await
            .with_context(|| {
                format!(
                    "Failed to spawn {} — is it installed and on PATH?",
                    wrap_yellow("git clone"),
                )
            })?;
        if !cmd.status.success() {
            Self::append_log(&cmd.stderr)?;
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
            let output = Command::new("git")
                .current_dir(&path)
                .args(["rev-parse", "--git-dir"])
                .output()
                .await
                .with_context(|| {
                    format!(
                        "Failed to spawn {} — is it installed and on PATH?",
                        wrap_yellow("git")
                    )
                })?;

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

        Command::new("git")
            .current_dir(&path)
            .args(["fetch", "origin", "--prune"])
            .output()
            .await
            .with_context(|| {
                format!(
                    "Failed to spawn {} — is it installed and on PATH?",
                    wrap_yellow("git")
                )
            })?;
        let upstream_ref = format!("refs/remotes/origin/{}", self.branch);
        // `git fetch` succeeds even when the configured branch does not exist.
        let output = Command::new("git")
            .current_dir(&path)
            .args(["show-ref", "--verify", "--quiet", &upstream_ref])
            .output()
            .await
            .with_context(|| {
                format!(
                    "Failed to spawn {} — is it installed and on PATH?",
                    wrap_yellow("git")
                )
            })?;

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

impl Config {
    /// Clone missing projects and optionally fetch existing checkouts.
    ///
    /// `projects` contains project names from the configuration. `concurrency`
    /// caps simultaneous git processes (`0` means all projects at once). When
    /// `upgrade` is true, existing checkouts are fetched. All failures are
    /// collected into one error message.
    pub(crate) async fn sync_projects(
        &self,
        projects: &[String],
        concurrency: usize,
        upgrade: bool,
    ) -> Result<()> {
        if projects.is_empty() {
            return Ok(());
        }
        let limit = if concurrency == 0 {
            projects.len()
        } else {
            concurrency
        };
        let results: Vec<Result<()>> = stream::iter(projects)
            .map(|name| async move {
                let project = self
                    .projects
                    .get(name)
                    .ok_or_else(|| anyhow!("Project `{name}` does not exist."))?;
                if !project.clone_if_missing(name).await? && upgrade {
                    project.fetch(name).await?;
                }
                Ok(())
            })
            .buffer_unordered(limit)
            .collect()
            .await;

        let errs: Vec<_> = results.into_iter().filter_map(Result::err).collect();
        if errs.is_empty() {
            return Ok(());
        }
        bail!(
            "Failed to clone project: {}. Check {} for more information.",
            errs.iter().map(wrap_yellow).collect::<Vec<_>>().join(", "),
            wrap_yellow("meikaku.log")
        )
    }
}
