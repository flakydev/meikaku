//! Lua bindings and checkout paths for projects.

mod clone;

use super::Lua;
use super::config::{Config, Project};
use anyhow::{Context, Result};
use mlua::Table;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tokio::runtime::Handle;

impl Project {
    /// Resolve the project checkout path `<at>/<name>`, expanding `~` and variables.
    ///
    /// Relative `at` values are anchored at the meikaku config directory.
    pub(crate) fn project_path(&self, name: &str) -> Result<PathBuf> {
        let raw = &self.at;
        let expanded =
            shellexpand::full(raw).with_context(|| format!("Could not shell expand {raw}"))?;
        let path = Path::new(expanded.as_ref());

        let config_dir = dirs::config_dir()
            .context("Cannot determine config directory")?
            .join("meikaku");
        let base = if path.is_relative() {
            config_dir.join(path)
        } else {
            path.to_path_buf()
        };
        Ok(base.join(name))
    }
}

impl Lua {
    /// Register `std.project.sync(projects, concurrency, upgrade?)`.
    pub(super) fn register_project(
        &self,
        table: &Table,
        config: Rc<Config>,
        handle: Handle,
    ) -> mlua::Result<()> {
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
