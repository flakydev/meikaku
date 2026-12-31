//! Configuration model, loading, and validation for `init.lua`.

pub use super::project::{Project, Task};
use crate::diag::{log, warn, wrap_yellow};
use anyhow::{Context, Result, anyhow, bail};
use mlua::{Function, MultiValue, Table, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Parsed meikaku configuration.
#[derive(Default)]
pub struct Config {
    /// Projects keyed by project name.
    pub(crate) projects: BTreeMap<String, Project>,
    /// Top-level tasks keyed by task name.
    pub(crate) tasks: BTreeMap<String, Task>,
}

/// Template written to `init.lua` when no configuration exists.
const DEFAULT_CONFIG: &str = r#"-- meikaku configuration (~/.config/meikaku/init.lua)
--
-- Run a project task with: mei <task> -p <project> [args...]
-- Without -p, only global `meikaku.task` tasks are available and run in the current directory.
--
-- Split config across files with std.import (relative to ~/.config/meikaku; also ~ and absolute):
-- std.import("projects.lua")

meikaku.project("default", {
  url = "https://example.com/to/project.git",
  at = "/path/to/projects", -- checkout path is <at>/<project name>
  branch = "main",
  sync = true, -- optional; false skips fetching an existing checkout
  tasks = {
    -- `ctx` is derived for each run:
    --   ctx.name  project name when invoked with -p
    --   ctx.cwd   project checkout directory
    --   ctx.args  CLI arguments after the task (1-indexed array)
    greet = {
      run = function(ctx)
        local target = ctx.args[1] or "world"
        -- Run a command directly (no shell); stdio is inherited.
        std.run({ "echo", "hello " .. target .. " from " .. ctx.name })
      end,
    },

    build = {
      run = function(ctx)
        local argv = { "cargo", "build" }
        if #ctx.args == 0 then
          -- Default when called as `mei build -p default`.
          table.insert(argv, "--profile")
          table.insert(argv, "dev")
        else
          -- Forward args, e.g. `mei build -p default --release --verbose`.
          for _, arg in ipairs(ctx.args) do
            table.insert(argv, arg)
          end
        end
        std.run(argv)
      end,
    },

    check = {
      run = function(ctx)
        -- Run a script relative to ctx.cwd; the argument list is optional.
        std.script("scripts/check.sh", ctx.args)
      end,
    },
  },
})

-- Global task (also the fallback if a project has no task with this name).
meikaku.task("sync", {
  run = function()
    -- std.sync(projects, concurrency, upgrade?)
    -- concurrency 0 = all at once; upgrade true fetches existing checkouts.
    std.sync({ "default" }, 4, false)
  end,
})
"#;

/// Write the default template to `~/.config/meikaku/init.lua` if it does not exist.
pub fn write_template() -> Result<()> {
    let config_dir = dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku");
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
/// Creates the default template if missing and returns an error if the file cannot be read or fails validation/execution.
pub fn load(lua: &mlua::Lua) -> Result<Config> {
    let config_dir = dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku");
    let path = config_dir.join("init.lua");

    if !path.exists() {
        bail!(
            "{} does not exist. Use {} to bootstrap a template or provide one yourself.",
            wrap_yellow(path.display()),
            wrap_yellow("mei --init")
        )
    }

    let source = fs::read_to_string(&path)
        .with_context(|| format!("Cannot read config at: {}", wrap_yellow(path.display())))?;

    let projects = lua.create_table().map_err(|error| anyhow!("{error}"))?;
    let tasks = lua.create_table().map_err(|error| anyhow!("{error}"))?;

    // Callbacks stage specs in these tables; the originals stay here for parsing later.
    Config::bind_declarations(lua, projects.clone(), tasks.clone())
        .map_err(|error| anyhow!("{error}"))
        .context("Failed to bind configuration API")?;

    // `std.import` must exist before `init.lua` runs.
    // `run`, `script`, and `sync` are added after the task is resolved.
    let std_table = lua.create_table().map_err(|error| anyhow!("{error}"))?;

    std_table
        .set(
            "import",
            lua.create_function(move |lua, raw: String| {
                let expanded = shellexpand::full(&raw).map_err(|error| {
                    mlua::Error::RuntimeError(format!(
                        "Could not expand import path `{raw}`: {error}"
                    ))
                })?;
                let resolved = Path::new(expanded.as_ref());
                let resolved = if resolved.is_absolute() {
                    resolved.to_path_buf()
                } else {
                    config_dir.join(resolved)
                };

                let source = fs::read_to_string(&resolved).map_err(|error| {
                    mlua::Error::RuntimeError(format!(
                        "Cannot import `{}`: {error}",
                        resolved.display()
                    ))
                })?;

                lua.load(&source).call::<MultiValue>(())
            })
            .map_err(|error| anyhow!("{error}"))?,
        )
        .map_err(|error| anyhow!("{error}"))?;
    lua.globals()
        .set("std", std_table)
        .map_err(|error| anyhow!("{error}"))?;

    lua.load(&source)
        .exec()
        .map_err(|error| anyhow!("{error}"))
        .with_context(|| format!("Failed to load config at: {}", wrap_yellow(path.display())))?;

    Config::from_declarations(lua, &projects, &tasks)
        .map_err(|error| anyhow!("{error}"))
        .with_context(|| format!("Failed to parse config at: {}", wrap_yellow(path.display())))
}

impl Config {
    /// Expose `meikaku.project` and `meikaku.task` to the Lua config file.
    fn bind_declarations(lua: &mlua::Lua, projects: Table, tasks: Table) -> mlua::Result<()> {
        let meikaku = lua.create_table()?;

        meikaku.set(
            "project",
            lua.create_function(move |_, (name, spec): (String, Table)| {
                if projects.contains_key(name.as_str())? {
                    return Err(Self::error(format!(
                        "Project `{name}` is defined more than once"
                    )));
                }
                projects.set(name, spec)?;
                Ok(())
            })?,
        )?;

        meikaku.set(
            "task",
            lua.create_function(move |_, (name, spec): (String, Table)| {
                if tasks.contains_key(name.as_str())? {
                    return Err(Self::error(format!(
                        "Task `{name}` is defined more than once"
                    )));
                }
                tasks.set(name, spec)?;
                Ok(())
            })?,
        )?;

        lua.globals().set("meikaku", meikaku)?;
        Ok(())
    }

    /// Build the final configuration from declarations staged in Lua tables.
    fn from_declarations(lua: &mlua::Lua, projects: &Table, tasks: &Table) -> mlua::Result<Self> {
        let mut config = Self::default();

        for pair in projects.pairs::<String, Table>() {
            let (name, spec) = pair?;
            config
                .projects
                .insert(name.clone(), Self::parse_project(lua, &name, &spec)?);
        }

        for pair in tasks.pairs::<String, Table>() {
            let (name, spec) = pair?;
            config
                .tasks
                .insert(name.clone(), Self::parse_task(lua, &name, &spec)?);
        }

        Ok(config)
    }

    /// Parse a `{ run = function(ctx) ... end }` task definition.
    fn parse_task(lua: &mlua::Lua, name: &str, spec: &Table) -> mlua::Result<Task> {
        Self::check_fields(spec, &["run"], &format!("task `{name}`"))?;
        let run: Function = spec
            .get::<Option<Function>>("run")?
            .ok_or_else(|| Self::error(format!("Task `{name}` is missing `run`")))?;
        Ok(Task {
            run: lua.create_registry_value(run)?,
        })
    }

    /// Parse a `{ url, at, branch, sync?, tasks? }` project definition.
    fn parse_project(lua: &mlua::Lua, name: &str, spec: &Table) -> mlua::Result<Project> {
        let context = format!("project `{name}`");
        Self::check_fields(spec, &["url", "at", "branch", "sync", "tasks"], &context)?;

        let required = |field: &str| -> mlua::Result<String> {
            spec.get::<Option<String>>(field)?
                .ok_or_else(|| Self::error(format!("{context} is missing `{field}`")))
        };
        let url = required("url")?;
        let at = required("at")?;
        let branch = required("branch")?;
        let sync = spec.get::<Option<bool>>("sync")?;

        let mut tasks = BTreeMap::new();
        if let Some(task_table) = spec.get::<Option<Table>>("tasks")? {
            for pair in task_table.pairs::<String, Table>() {
                let (task_name, task_spec) = pair?;
                tasks.insert(
                    task_name.clone(),
                    Self::parse_task(lua, &task_name, &task_spec)?,
                );
            }
        }

        Ok(Project {
            url,
            at,
            branch,
            sync,
            tasks,
        })
    }

    /// Reject any keys in `table` that are not listed in `allowed`.
    fn check_fields(table: &Table, allowed: &[&str], context: &str) -> mlua::Result<()> {
        for pair in table.pairs::<String, Value>() {
            let (key, _) = pair?;
            if !allowed.contains(&key.as_str()) {
                return Err(Self::error(format!("Unknown field `{key}` in {context}")));
            }
        }
        Ok(())
    }

    /// Build a Lua runtime error from a displayable message.
    fn error(message: impl Into<String>) -> mlua::Error {
        mlua::Error::RuntimeError(message.into())
    }
}
