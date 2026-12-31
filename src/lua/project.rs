//! Lua bindings and checkout paths for projects.

mod clone;

use anyhow::{Context, Result};
use mlua::RegistryKey;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A project managed by meikaku.
pub struct Project {
    /// Remote URL passed to `git clone`.
    pub(crate) url: String,
    /// Base directory where the project checkout is stored.
    pub(crate) at: String,
    /// Branch expected on the `origin` remote.
    pub(crate) branch: String,
    /// Optional opt-out for syncing an existing checkout.
    pub(crate) sync: Option<bool>,
    /// Tasks scoped to this project.
    pub(crate) tasks: BTreeMap<String, Task>,
}

/// A task backed by a Lua function stored in the Lua registry.
pub struct Task {
    /// Registry key for the task's `run(ctx)` function.
    pub(crate) run: RegistryKey,
}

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
