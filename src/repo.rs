pub mod clone;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A package source configured in `meikaku.toml`.
#[derive(Deserialize, Serialize, PartialEq, Eq, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    pub url: String,
    pub at: String,
    pub branch: String,
    pub sync: Option<bool>,
    // pub timeout: Option<String>,
    // pub env: Option<BTreeMap<String, String>>,
}

impl Repo {
    /// Local clone location.
    fn resolve_path(&self) -> Result<PathBuf> {
        // expand ~ and $VAR
        let raw = &self.at;

        let expanded =
            shellexpand::full(raw).with_context(|| format!("Could not shell expand {raw}"))?;
        let path = Path::new(expanded.as_ref());

        let config_dir = dirs::config_dir()
            .context("Cannot determine config directory")?
            .join("meikaku");
        // join if relative
        if path.is_relative() {
            Ok(config_dir.join(path))
        } else {
            Ok(path.to_path_buf())
        }
    }

    pub fn repo_path(&self, name: &str) -> Result<PathBuf> {
        Ok(self.resolve_path()?.join(name))
    }
}
