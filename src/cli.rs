//! Command-line interface and task dispatch.

pub mod run;

use crate::lua::Lua;
use crate::{diag::wrap_yellow, lua::config};
use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};
use std::rc::Rc;

/// Run a configured task, optionally inside a project.
#[derive(Parser, Debug)]
#[command(name = "meikaku", version, about)]
pub struct Cli {
    /// Name of the task to execute.
    pub(crate) task: Option<String>,

    /// Execute the task in this project's checkout.
    #[arg(short, long)]
    pub(crate) project: Option<String>,

    /// Arguments forwarded to the task as `ctx.args`.
    #[arg(allow_hyphen_values = true)]
    pub(crate) args: Vec<String>,

    #[command(subcommand)]
    pub(crate) command: Option<Commands>,
}
#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Write a default template to ~/.config/meikaku/init.lua
    Init,
}

/// Load the Lua configuration and execute the requested task.
pub(crate) fn run() -> Result<()> {
    let cli = Cli::parse();
    if let Some(command) = cli.command {
        match command {
            Commands::Init => {
                config::create_config()?;
                return Ok(());
            }
        }
    };

    if let Some(tasks) = cli.task {
        let lua = Lua::new();
        let config = Rc::new(lua.load_config()?);
        let (task, cwd) = match &cli.project {
            Some(name) => {
                let project = config
                    .projects
                    .get(name)
                    .ok_or_else(|| anyhow!("Project {} does not exist.", wrap_yellow(name)))?;

                let Some(task) = project
                    .tasks
                    .get(&tasks)
                    .or_else(|| config.tasks.get(&tasks))
                else {
                    bail!(
                        "Task {} does not exist for project {}.",
                        wrap_yellow(&tasks),
                        wrap_yellow(name)
                    )
                };
                (task, project.project_path(name)?)
            }
            None => {
                let task = config
                    .tasks
                    .get(&tasks)
                    .ok_or_else(|| anyhow!("Task {} does not exist.", wrap_yellow(&tasks)))?;
                let cwd = std::env::current_dir().context("Cannot determine current directory.")?;
                (task, cwd)
            }
        };

        let runtime = tokio::runtime::Runtime::new().context("Failed to start async runtime")?;
        lua.register(Rc::clone(&config), cwd.clone(), runtime.handle().clone())?;

        lua.run_task(task, cli.project.as_deref(), &cwd, &cli.args)
            .with_context(|| format!("Task {} failed", wrap_yellow(&tasks)))?;
        return Ok(());
    };
    bail!("No task was specified.");
}
