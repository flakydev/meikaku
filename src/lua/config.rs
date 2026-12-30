//! Configuration model, loading, and validation for `init.lua`.

use crate::diag::{log, wrap_yellow};
use anyhow::{Context, Result, anyhow, bail};
use mlua::{Function, RegistryKey, Table, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::rc::Rc;

/// Parsed meikaku configuration.
#[derive(Default)]
pub struct Config {
    /// Projects keyed by project name.
    pub(crate) projects: BTreeMap<String, Project>,
    /// Top-level tasks keyed by task name.
    pub(crate) tasks: BTreeMap<String, Task>,
}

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

/// Template written to `init.lua` when no configuration exists.
const DEFAULT_CONFIG: &str = r#"meikaku.project("default", {
  url = "https://example.com/to/project.git",
  at = "/path/to/dir",
  branch = "main",
})

meikaku.task("sync", {
  run = function()
    --[[ std.project.sync(
        <list of projects>,
        <amount of cloning at the same time>,
        <whether you want the projects to fetch latest or not>
        ) ]]--
    std.project.sync({ "default" }, 4, false)
  end,
})
"#;

/// Writes a template and returns an error if `~/.config/meikaku/init.lua` does not exist.
pub fn create_config() -> Result<()> {
    let config_dir = dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku");
    let path = config_dir.join("init.lua");
    if path.exists() {
        bail!("{} already existed.", wrap_yellow(path.display()))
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
pub fn load(lua: &mlua::Lua) -> Result<Config> {
    let config_dir = dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku");
    let path = config_dir.join("init.lua");

    if !path.exists() {
        create_config()?;
        bail!("No configuration file was found");
    }

    let source = fs::read_to_string(&path)
        .with_context(|| format!("Cannot read config at: {}", wrap_yellow(path.display())))?;
    let shared = Rc::new(RefCell::new(Config::default()));
    Config::register_declarations(lua, Rc::clone(&shared))
        .map_err(|error| anyhow!("{error}"))
        .context("Failed to register configuration API")?;

    lua.load(&source)
        .set_name(path.display().to_string())
        .exec()
        .map_err(|error| anyhow!("{error}"))
        .with_context(|| format!("Failed to load config at: {}", wrap_yellow(path.display())))?;

    let config = shared.take();

    Ok(config)
}

impl Config {
    /// Expose `meikaku.project` and `meikaku.task` to the Lua config file.
    fn register_declarations(lua: &mlua::Lua, config: Rc<RefCell<Self>>) -> mlua::Result<()> {
        let meikaku = lua.create_table()?;

        let project_config = Rc::clone(&config);
        meikaku.set(
            "project",
            lua.create_function(move |lua, (name, spec): (String, Table)| {
                let project = Self::parse_project(lua, &name, &spec)?;
                let mut config = project_config.borrow_mut();
                if config.projects.contains_key(&name) {
                    return Err(Self::error(format!(
                        "Project `{name}` is defined more than once"
                    )));
                }
                config.projects.insert(name, project);
                Ok(())
            })?,
        )?;

        meikaku.set(
            "task",
            lua.create_function(move |lua, (name, spec): (String, Table)| {
                let task = Self::parse_task(lua, &name, &spec)?;
                let mut config = config.borrow_mut();
                if config.tasks.contains_key(&name) {
                    return Err(Self::error(format!(
                        "Task `{name}` is defined more than once"
                    )));
                }
                config.tasks.insert(name, task);
                Ok(())
            })?,
        )?;

        lua.globals().set("meikaku", meikaku)?;
        Ok(())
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
