use super::repo::Repo;
use crate::diag::wrap_yellow;
use anyhow::bail;
use anyhow::{Context, Result};
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;

#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub project: BTreeMap<String, Repo>,
}

impl Config {
    pub fn load() -> Result<Self> {
        let config_dir = dirs::config_dir()
            .context("Cannot determine config directory")?
            .join("meikaku");
        let path = config_dir.join("meikaku.toml");
        if path.exists() {
            let cfg_content = std::fs::read_to_string(&path).with_context(|| {
                format!("Cannot read config at: {}", wrap_yellow(path.display()))
            })?;
            let cfg: Self = toml::from_str(&cfg_content).with_context(|| {
                format!("Failed to parse TOML at: {}", wrap_yellow(path.display()))
            })?;
            return Ok(cfg);
        }
        let project_default = Repo {
            url: String::from("https://example.com/to/repo.git"),
            at: String::from("/path/to/dir"),
            branch: String::from("main"),
            sync: None,
        };
        let config_default = BTreeMap::from([(String::from("default"), project_default)]);
        let config = Self {
            project: config_default,
        };
        let toml_string = toml::to_string(&config).context("Failed to serialize default config")?;
        if !config_dir.exists() {
            fs::create_dir(&config_dir).with_context(|| {
                format!(
                    "Failed to create config directory at {}",
                    config_dir.display()
                )
            })?;
        }
        fs::write(&path, toml_string)
            .with_context(|| format!("Cannot write config to {}", wrap_yellow(path.display())))?;
        bail!(
            "No configuration file was found. A default template has been generated at {}",
            wrap_yellow(path.display())
        )
    }
}
