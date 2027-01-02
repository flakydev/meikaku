//! Async project syncing.

use super::Config;
use crate::diag::wrap_yellow;
use anyhow::{Result, anyhow, bail};
use futures::stream::{self, StreamExt};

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
