use super::repo::Repo;
use crate::colors;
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
    pub const fn new() -> Self {
        Self {
            project: BTreeMap::new(),
        }
    }
    pub fn load() -> Result<Self> {
        let config_dir = dirs::config_dir()
            .context("Cannot determine config directory")?
            .join("meikaku");
        let path = config_dir.join("meikaku.toml");
        if path.exists() {
            let cfg_content = std::fs::read_to_string(&path).with_context(|| {
                format!(
                    "Cannot read config at: {}",
                    colors::wrap_yellow(path.display())
                )
            })?;
            let cfg: Self = toml::from_str(&cfg_content).with_context(|| {
                format!(
                    "Failed to parse TOML at: {}",
                    colors::wrap_yellow(path.display())
                )
            })?;
            Ok(cfg)
        } else {
            let config = Self::new();
            let toml_string =
                toml::to_string(&config).context("Failed to serialize empty config")?;
            if !config_dir.exists() {
                fs::create_dir(&config_dir).with_context(|| {
                    format!(
                        "Failed to create config directory at {}",
                        config_dir.display()
                    )
                })?;
            }
            fs::write(&path, toml_string).context("Cannot write config to current directory")?;
            Ok(config)
        }
    }
}
