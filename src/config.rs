//! Configuration types, loading, and path resolution.
//!
//! Config files are executable Lua, and imports run inline, so loading happens
//! in two phases:
//!
//! 1. **Run config.** The Lua prelude defines `std`; `std.project` and
//!    `std.task` validate declarations top to bottom and store them in
//!    normalized project/task tables. Referenced projects must already be
//!    declared; duplicate names in the same scope are rejected.
//! 2. **Build `Config`.** Rust converts those tables into `Project` and `Task`
//!    values, creating Lua registry keys for task callbacks.

use crate::diag::{log, warn, wrap_yellow};
use crate::project::{Project, Task};
use anyhow::{Context, Result, anyhow, bail};
use std::collections::BTreeMap;
use std::fs;

mod loader;
mod paths;
mod sync;

pub use paths::resolve_config_path;

/// Final validated configuration returned by [`load`].
pub struct Config {
    /// Projects by name. Each contains checkout metadata and tasks bound to it.
    pub(crate) projects: BTreeMap<String, Project>,
    /// Tasks declared for global scope with `std.task({}, name, spec)`.
    pub(crate) global_tasks: BTreeMap<String, Task>,
}

/// Template written to `init.lua` when no configuration exists.
const DEFAULT_CONFIG: &str = include_str!("./lua/default_config.lua");

/// Write the default template to `~/.config/meikaku/init.lua` if it does not exist.
pub fn write_template() -> Result<()> {
    let config_dir = paths::config_dir()?;
    let path = config_dir.join("init.lua");
    if path.exists() {
        warn!("{} already existed.", wrap_yellow(path.display()));
        return Ok(());
    }
    fs::create_dir_all(&config_dir).with_context(|| {
        format!(
            "Failed to create config directory at {}",
            config_dir.display()
        )
    })?;

    fs::write(&path, DEFAULT_CONFIG)
        .with_context(|| format!("Cannot write config to {}", wrap_yellow(path.display())))?;

    log!(
        "A default template was written to {}",
        wrap_yellow(path.display())
    );

    Ok(())
}

/// Find, parse, and validate `~/.config/meikaku/init.lua`.
///
/// Returns an error if the file is missing, unreadable, or fails validation/execution.
pub fn load(lua: &mlua::Lua) -> Result<Config> {
    let config_path = paths::config_dir()?.join("init.lua");

    if !config_path.exists() {
        bail!(
            "{} does not exist. Use {} to bootstrap a template or provide one yourself.",
            wrap_yellow(config_path.display()),
            wrap_yellow("mei --init")
        )
    }

    loader::load_lua_config(
        lua,
        &config_path,
        &fs::read_to_string(&config_path).with_context(|| {
            format!(
                "Cannot read config at: {}",
                wrap_yellow(config_path.display())
            )
        })?,
    )
    .map_err(|error| anyhow!("{error}"))
    .with_context(|| {
        format!(
            "Failed to load config at: {}",
            wrap_yellow(config_path.display())
        )
    })
}
