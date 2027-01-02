//! Loading, validating, and storing `~/.config/meikaku/init.lua`.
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
use futures::stream::{self, StreamExt};
use mlua::{Function, Table};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Final validated configuration returned by [`load`].
pub struct Config {
    /// Projects by name. Each contains checkout metadata and tasks bound to it.
    pub(crate) projects: BTreeMap<String, Project>,
    /// Tasks declared for global scope with `std.task({}, name, spec)`.
    pub(crate) global_tasks: BTreeMap<String, Task>,
}

/// Template written to `init.lua` when no configuration exists.
const DEFAULT_CONFIG: &str = include_str!("default_config.lua");

/// Config-time Lua prelude that defines `std.project`, `std.task`, `std.exists`,
/// and `std.import`.
const STD_PRELUDE: &str = include_str!("std.lua");

/// Return the meikaku config directory: `~/.config/meikaku`.
fn config_dir() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku"))
}

/// Expand `raw` and resolve relative paths against `base`.
fn resolve_path(base: &Path, raw: &str) -> Result<PathBuf> {
    let expanded = shellexpand::full(raw).with_context(|| format!("Could not expand `{raw}`"))?;
    let path = Path::new(expanded.as_ref());
    Ok(if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    })
}

/// Expand `raw` and resolve relative paths against the meikaku config directory.
pub fn resolve_config_path(raw: &str) -> Result<PathBuf> {
    resolve_path(&config_dir()?, raw)
}

/// Find the directory of the nearest Lua chunk loaded from a file.
fn caller_dir(lua: &mlua::Lua) -> Option<PathBuf> {
    let mut level = 0;
    loop {
        let source = lua.inspect_stack(level, |debug| {
            debug.source().source.map(std::borrow::Cow::into_owned)
        })?;
        if let Some(path) = source.as_deref().and_then(|s| s.strip_prefix('@')) {
            return Path::new(path).parent().map(Path::to_path_buf);
        }
        level += 1;
    }
}

/// Expand `raw` and resolve relative paths against the calling Lua file's directory.
fn resolve_caller_path(lua: &mlua::Lua, raw: &str) -> Result<PathBuf> {
    let base = match caller_dir(lua) {
        Some(directory) => directory,
        None => config_dir()?,
    };
    resolve_path(&base, raw)
}

/// Write the default template to `~/.config/meikaku/init.lua` if it does not exist.
pub fn write_template() -> Result<()> {
    let config_dir = config_dir()?;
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
    let config_path = config_dir()?.join("init.lua");

    if !config_path.exists() {
        bail!(
            "{} does not exist. Use {} to bootstrap a template or provide one yourself.",
            wrap_yellow(config_path.display()),
            wrap_yellow("mei --init")
        )
    }

    load_lua_config(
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

/// Install the config API, execute `init.lua`, then resolve its declarations.
fn load_lua_config(lua: &mlua::Lua, config_path: &Path, source: &str) -> mlua::Result<Config> {
    let declarations = install_config_api(lua)?;

    // `std.import` executes imported files immediately in this same Lua state,
    // appending to the same ordered declarations table.
    lua.load(source)
        .set_name(format!("@{}", config_path.display()))
        .exec()?;

    resolve_declarations(lua, &declarations)
}

/// Install the Lua `std` prelude and return its normalized declaration tables.
///
/// Rust exposes only `resolve_path` and `exists` as private primitives.
/// Task-time `std` helpers (`run`, `script`, `sync`) are installed later by
/// [`crate::lua::bind_task`].
fn install_config_api(lua: &mlua::Lua) -> mlua::Result<Table> {
    let primitives = lua.create_table()?;

    primitives.set(
        "resolve_path",
        lua.create_function(|lua, raw: String| {
            resolve_caller_path(lua, &raw)
                .map(|path| path.to_string_lossy().into_owned())
                .map_err(|error| runtime_error(format!("{error:#}")))
        })?,
    )?;

    primitives.set(
        "exists",
        lua.create_function(|_, path: String| Ok(Path::new(&path).exists()))?,
    )?;

    let api: Table = lua
        .load(STD_PRELUDE)
        .set_name("=meikaku-std")
        .call(primitives)?;

    api.get("declarations")
}

/// Build the final [`Config`] from the prelude's normalized declaration tables.
fn resolve_declarations(lua: &mlua::Lua, declarations: &Table) -> mlua::Result<Config> {
    let declared_projects: Table = declarations.get("projects")?;
    let declared_global_tasks: Table = declarations.get("global_tasks")?;
    let declared_project_tasks: Table = declarations.get("project_tasks")?;

    let mut config = Config {
        projects: BTreeMap::new(),
        global_tasks: BTreeMap::new(),
    };

    for pair in declared_projects.pairs::<String, Table>() {
        let (name, metadata) = pair?;
        config
            .projects
            .insert(name, Config::parse_project(&metadata)?);
    }

    for pair in declared_global_tasks.pairs::<String, Table>() {
        let (name, spec) = pair?;
        let task = Config::parse_task(lua, &spec)?;
        config.global_tasks.insert(name, task);
    }

    for pair in declared_project_tasks.pairs::<String, Table>() {
        let (project_name, tasks) = pair?;
        let project = config
            .projects
            .get_mut(&project_name)
            .ok_or_else(|| runtime_error(format!("Project `{project_name}` does not exist")))?;
        for task_pair in tasks.pairs::<String, Table>() {
            let (name, spec) = task_pair?;
            let task = Config::parse_task(lua, &spec)?;
            project.tasks.insert(name, task);
        }
    }

    Ok(config)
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

    /// Store a validated `{ run = function(ctx) ... end }` task spec.
    fn parse_task(lua: &mlua::Lua, spec: &Table) -> mlua::Result<Task> {
        let run: Function = spec.get("run")?;
        Ok(Task {
            run: lua.create_registry_value(run)?,
        })
    }

    /// Store validated `{ url, at, branch, sync? }` project metadata.
    fn parse_project(metadata: &Table) -> mlua::Result<Project> {
        Ok(Project {
            url: metadata.get("url")?,
            at: metadata.get("at")?,
            branch: metadata.get("branch")?,
            sync: metadata.get("sync")?,
            tasks: BTreeMap::new(),
        })
    }
}

/// Build a Lua runtime error from a displayable message.
fn runtime_error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(message.into())
}
