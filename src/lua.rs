//! Lua host wrapper and built-in `std` namespace.

pub mod config;
mod process;
mod project;

use crate::lua::config::{Config, Task};
use anyhow::{Result, anyhow};
use mlua::Function;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tokio::runtime::Handle;

/// Thin wrapper around the Lua state used for config and tasks.
pub struct Lua(mlua::Lua);

impl Lua {
    /// Create a Lua state with the standard libraries loaded.
    pub(crate) fn new() -> Self {
        Self(mlua::Lua::new())
    }

    /// Load `init.lua` into this Lua state and return its configuration.
    pub(crate) fn load_config(&self) -> Result<Config> {
        config::load(&self.0)
    }

    /// Register `std.*` for a task running in `cwd`.
    pub(crate) fn register(&self, config: Rc<Config>, cwd: PathBuf, handle: Handle) -> Result<()> {
        self.register_std(config, cwd, handle)
            .map_err(|error| anyhow!("{error}"))
    }

    /// Call a task's Lua function with its `ctx` table.
    pub(crate) fn run_task(
        &self,
        task: &Task,
        project: Option<&str>,
        cwd: &Path,
        args: &[String],
    ) -> Result<()> {
        self.call_task(task, project, cwd, args)
            .map_err(|error| anyhow!("{error}"))
    }

    /// Build and invoke the task callback, returning raw Lua errors.
    fn call_task(
        &self,
        task: &Task,
        project: Option<&str>,
        cwd: &Path,
        args: &[String],
    ) -> mlua::Result<()> {
        let ctx = self.0.create_table()?;
        if let Some(name) = project {
            ctx.set("project", name)?;
        }
        ctx.set("cwd", cwd.to_string_lossy().into_owned())?;

        let lua_args = self.0.create_table()?;
        for (index, arg) in args.iter().enumerate() {
            lua_args.set(index + 1, arg.as_str())?;
        }
        ctx.set("args", lua_args)?;

        let callback: Function = self.0.registry_value(&task.run)?;
        callback.call::<()>(ctx)
    }

    /// Register the standard library tables without wrapping errors.
    fn register_std(&self, config: Rc<Config>, cwd: PathBuf, handle: Handle) -> mlua::Result<()> {
        let std_table = self.0.create_table()?;

        let process = self.0.create_table()?;
        self.register_process(&process, cwd)?;
        std_table.set("process", process)?;

        let project = self.0.create_table()?;
        self.register_project(&project, config, handle)?;
        std_table.set("project", project)?;

        self.0.globals().set("std", std_table)?;
        Ok(())
    }
}
