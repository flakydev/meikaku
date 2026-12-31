//! Lua host wrapper and built-in `std` namespace.

pub mod config;
mod project;
mod stdlib;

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
    pub(crate) fn register(
        &self,
        config: Rc<Config>,
        cwd: PathBuf,
        handle: Handle,
    ) -> mlua::Result<()> {
        let std_table = self.0.create_table()?;
        self.0.globals().set("std", &std_table)?;
        self.register_std(&std_table, cwd, config, handle)?;
        Ok(())
    }

    /// Call a task's Lua function with its `ctx` table.
    pub(crate) fn run_task(
        &self,
        task: &Task,
        name: Option<&str>,
        cwd: &Path,
        args: &[String],
    ) -> Result<()> {
        self.call_task(task, name, cwd, args)
            .map_err(|error| anyhow!("{error}"))
    }

    /// Build and invoke the task callback, returning raw Lua errors.
    fn call_task(
        &self,
        task: &Task,
        name: Option<&str>,
        cwd: &Path,
        args: &[String],
    ) -> mlua::Result<()> {
        let ctx = self.0.create_table()?;
        if let Some(name) = name {
            ctx.set("name", name)?;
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
}
