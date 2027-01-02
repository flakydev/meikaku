//! Loading, validating, and storing `~/.config/meikaku/init.lua`.
//!
//! Config files are executable Lua, and imports run inline, so loading happens
//! in two phases:
//!
//! 1. **Record declarations.** `meikaku.project` and `meikaku.task` append
//!    their raw arguments to one ordered declarations table.
//! 2. **Resolve declarations top to bottom.** A project declaration becomes a
//!    `Project`. A task declaration is attached to `Config::global_tasks`
//!    (`{}`) or to each named project's `Project::tasks`. Referenced projects
//!    must already be declared; duplicate names in the same scope are rejected.

use crate::diag::{log, warn, wrap_yellow};
use crate::lua_helper::{set_function, string_list};
use crate::project::{Project, Task};
use anyhow::{Context, Result, anyhow, bail};
use futures::stream::{self, StreamExt};
use mlua::{Function, MultiValue, Table, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Final validated configuration returned by [`load`].
pub struct Config {
    /// Projects by name. Each contains checkout metadata and tasks bound to it.
    pub(crate) projects: BTreeMap<String, Project>,
    /// Tasks declared for global scope with `meikaku.task({}, name, spec)`.
    pub(crate) global_tasks: BTreeMap<String, Task>,
}

/// Template written to `init.lua` when no configuration exists.
const DEFAULT_CONFIG: &str = include_str!("default_config.lua");

/// Return the meikaku config directory: `~/.config/meikaku`.
fn config_dir() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku"))
}

/// Expand `raw` and resolve relative paths against the meikaku config directory.
pub fn resolve_config_path(raw: &str) -> Result<PathBuf> {
    let expanded = shellexpand::full(raw).with_context(|| format!("Could not expand `{raw}`"))?;
    let path = Path::new(expanded.as_ref());
    Ok(if path.is_absolute() {
        path.to_path_buf()
    } else {
        config_dir()?.join(path)
    })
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

    let config_source = fs::read_to_string(&config_path).with_context(|| {
        format!(
            "Cannot read config at: {}",
            wrap_yellow(config_path.display())
        )
    })?;

    load_lua_config(lua, &config_source)
        .map_err(|error| anyhow!("{error}"))
        .with_context(|| {
            format!(
                "Failed to load config at: {}",
                wrap_yellow(config_path.display())
            )
        })
}

/// Install the config API, execute `init.lua`, then resolve its declarations.
fn load_lua_config(lua: &mlua::Lua, source: &str) -> mlua::Result<Config> {
    let declarations = install_config_api(lua)?;

    // `std.import` executes imported files immediately in this same Lua state,
    // appending to the same ordered declarations table.
    lua.load(source).exec()?;

    resolve_declarations(lua, &declarations)
}

/// Install `meikaku.project`, `meikaku.task`, `std.exists`, and `std.import`.
///
/// Returns the ordered table that declarations are recorded into. Task-time
/// `std` helpers (`run`, `script`, `sync`) are installed later by
/// [`crate::lua::bind_task`].
fn install_config_api(lua: &mlua::Lua) -> mlua::Result<Table> {
    // Callbacks record raw arguments in order; `resolve_declarations` validates them.
    let declarations = lua.create_table()?;
    let meikaku = lua.create_table()?;

    let project_declarations = declarations.clone();
    set_function(
        lua,
        &meikaku,
        "project",
        move |lua, (name, metadata): (String, Table)| {
            let declaration = lua.create_table()?;
            declaration.set("kind", "project")?;
            declaration.set("name", name)?;
            declaration.set("metadata", metadata)?;
            project_declarations.raw_push(declaration)?;
            Ok(())
        },
    )?;

    let task_declarations = declarations.clone();
    set_function(
        lua,
        &meikaku,
        "task",
        move |lua, (target_projects, name, spec): (Table, String, Table)| {
            let declaration = lua.create_table()?;
            declaration.set("kind", "task")?;
            declaration.set("projects", target_projects)?;
            declaration.set("name", name)?;
            declaration.set("spec", spec)?;
            task_declarations.raw_push(declaration)?;
            Ok(())
        },
    )?;

    lua.globals().set("meikaku", meikaku)?;

    let std_table = lua.create_table()?;

    set_function(lua, &std_table, "exists", move |_, raw: String| {
        let path =
            resolve_config_path(&raw).map_err(|error| runtime_error(format!("{error:#}")))?;
        Ok(path.exists())
    })?;

    set_function(lua, &std_table, "import", move |lua, raw: String| {
        let resolved =
            resolve_config_path(&raw).map_err(|error| runtime_error(format!("{error:#}")))?;
        let source = fs::read_to_string(&resolved).map_err(|error| {
            runtime_error(format!("Cannot import `{}`: {error}", resolved.display()))
        })?;
        lua.load(&source).call::<MultiValue>(())
    })?;

    lua.globals().set("std", std_table)?;

    Ok(declarations)
}

/// Turn recorded Lua declarations into the final validated [`Config`].
///
/// Declarations are processed in order: projects must be declared before the
/// tasks that reference them.
fn resolve_declarations(lua: &mlua::Lua, declarations: &Table) -> mlua::Result<Config> {
    let mut config = Config {
        projects: BTreeMap::new(),
        global_tasks: BTreeMap::new(),
    };

    for declaration in declarations.sequence_values::<Table>() {
        let declaration = declaration?;
        let kind: String = declaration.get("kind")?;
        let name: String = declaration.get("name")?;

        match kind.as_str() {
            "project" => {
                if config.projects.contains_key(&name) {
                    return Err(runtime_error(format!(
                        "Project `{name}` is defined more than once"
                    )));
                }
                let metadata: Table = declaration.get("metadata")?;
                config
                    .projects
                    .insert(name.clone(), Config::parse_project(&name, &metadata)?);
            }
            "task" => {
                let spec: Table = declaration.get("spec")?;
                let target_projects: Table = declaration.get("projects")?;
                let project_names = string_list(&target_projects)?;

                if project_names.is_empty() {
                    // Empty project list = global scope. Runs without `-p` in the
                    // current directory, in a namespace separate from project tasks.
                    if config.global_tasks.contains_key(&name) {
                        return Err(duplicate_task_error(&name));
                    }
                    let task = Config::parse_task(lua, &name, &spec)?;
                    config.global_tasks.insert(name, task);
                    continue;
                }

                // Project scope. The same task name may exist in other projects
                // (or globally), but not twice in the same project.
                for project_name in project_names {
                    let project = config.projects.get_mut(&project_name).ok_or_else(|| {
                        runtime_error(format!(
                            "Task `{name}` references unknown project `{project_name}`"
                        ))
                    })?;
                    if project.tasks.contains_key(&name) {
                        return Err(duplicate_task_error(&name));
                    }
                    let task = Config::parse_task(lua, &name, &spec)?;
                    project.tasks.insert(name.clone(), task);
                }
            }
            other => {
                return Err(runtime_error(format!("Unknown declaration kind `{other}`")));
            }
        }
    }

    Ok(config)
}

/// Error for a task name already used in the same global/project scope.
fn duplicate_task_error(name: &str) -> mlua::Error {
    runtime_error(format!("Task `{name}` is defined more than once"))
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

    /// Parse a `{ run = function(ctx) ... end }` task spec.
    fn parse_task(lua: &mlua::Lua, name: &str, spec: &Table) -> mlua::Result<Task> {
        check_fields(spec, &["run"], &format!("task `{name}`"))?;
        let run: Function = spec
            .get::<Option<Function>>("run")?
            .ok_or_else(|| runtime_error(format!("Task `{name}` is missing `run`")))?;
        Ok(Task {
            run: lua.create_registry_value(run)?,
        })
    }

    /// Parse a `{ url, at, branch, sync? }` project metadata table.
    fn parse_project(name: &str, metadata: &Table) -> mlua::Result<Project> {
        let context = format!("project `{name}`");
        check_fields(metadata, &["url", "at", "branch", "sync"], &context)?;

        let required = |field: &str| -> mlua::Result<String> {
            metadata
                .get::<Option<String>>(field)?
                .ok_or_else(|| runtime_error(format!("{context} is missing `{field}`")))
        };
        let url = required("url")?;
        let at = required("at")?;
        let branch = required("branch")?;
        let sync = metadata.get::<Option<bool>>("sync")?;

        Ok(Project {
            url,
            at,
            branch,
            sync,
            tasks: BTreeMap::new(),
        })
    }
}

/// Reject any keys in `table` that are not listed in `allowed`.
fn check_fields(table: &Table, allowed: &[&str], context: &str) -> mlua::Result<()> {
    for pair in table.pairs::<String, Value>() {
        let (key, _) = pair?;
        if !allowed.contains(&key.as_str()) {
            return Err(runtime_error(format!("Unknown field `{key}` in {context}")));
        }
    }
    Ok(())
}

/// Build a Lua runtime error from a displayable message.
fn runtime_error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::RuntimeError(message.into())
}
