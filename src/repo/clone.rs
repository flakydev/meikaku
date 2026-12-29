use super::Repo;
use crate::diag::{self, log, warn, wrap_green, wrap_yellow};

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use std::sync::Arc;
use tokio::{fs::OpenOptions, sync::Mutex};

impl Repo {
    async fn append_log(data: impl AsRef<[u8]>) -> Result<()> {
        let path = std::env::current_dir()
            .context("Cannot determine current directory.")?
            .join("meikaku.log");

        let file = Arc::new(Mutex::new(
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .await?,
        ));
        let file = Arc::clone(&file);
        diag::write(&file, data).await?;
        Ok(())
    }
    /// Full repository clone into the specified directory.
    async fn clone(&self, name: &str) -> Result<()> {
        let path = self.repo_path(name)?;

        let cmd = Command::new("git")
            .args(["clone", self.url.as_str()])
            .args([&path])
            .output()
            .await
            .with_context(|| {
                format!(
                    "Failed to spawn {} — is it installed and on PATH?",
                    wrap_yellow("git clone"),
                )
            })?;
        if !cmd.status.success() {
            Self::append_log(&cmd.stderr).await?;
            bail!("{}", wrap_yellow(name));
        }
        Ok(())
    }

    /// Ensure the configured source is present locally.
    ///
    /// Return `Ok(true)` when a fresh clone happens and
    /// `Ok(false)` if the repository already cloned.
    pub async fn clone_if_missing(&self, name: &str) -> Result<bool> {
        let path = self.repo_path(name)?;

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
                bail!("{} is not a Git repository!", wrap_yellow(path.display()));
            }
            return Ok(false);
        }
        self.clone(name).await?;
        log!(
            "{} {}",
            wrap_green("Successfully cloned repository"),
            wrap_yellow(name)
        );
        Ok(true)
    }

    /// Fetch the configured branch so `origin/<branch>` is current.
    pub async fn sync(&self, name: &str) -> Result<()> {
        if let Some(sync_mode) = self.sync
            && !sync_mode
        {
            warn!("Repository {} was not synced.", wrap_yellow(name));
            return Ok(());
        }
        let path = self.repo_path(name)?;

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
                "Branch {} not found in {} for repository {}",
                wrap_yellow(&self.branch),
                wrap_yellow("origin"),
                wrap_yellow(name),
            );
        }
        log!(
            "{} {}",
            wrap_green("Successfully synced repository"),
            wrap_yellow(name)
        );
        Ok(())
    }
}
