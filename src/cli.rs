//! Command-line interface and task dispatch.

pub mod run;

use crate::diag::wrap_yellow;
use crate::lua::{self, config};
use anyhow::{Context, Result, anyhow, bail};
use clap::Parser;
use std::rc::Rc;

/// Run a configured task, optionally inside a project.
#[derive(Parser, Debug)]
#[command(name = "meikaku", version, about, disable_help_subcommand = true)]
pub struct Cli {
    /// Write a default template to ~/.config/meikaku/init.lua
    #[arg(short, long, conflicts_with_all = ["task", "project", "args"])]
    pub(crate) init: bool,

    /// Name of the task to execute.
    pub(crate) task: Option<String>,

    /// Execute the task in this project's checkout.
    #[arg(short, long)]
    pub(crate) project: Option<String>,

    /// Arguments forwarded to the task as `ctx.args`.
    #[arg(allow_hyphen_values = true)]
    pub(crate) args: Vec<String>,
}

/// Load the Lua configuration and execute the requested task.
pub fn run() -> Result<()> {
    let cli = Cli::parse();

    if cli.init {
        config::write_template()?;
        return Ok(());
    }

    let lua = mlua::Lua::new();
    let config = Rc::new(config::load(&lua)?);

    if let Some(tasks) = &cli.task {
        let (task, cwd) = if let Some(name) = &cli.project {
            let project = config
                .projects
                .get(name)
                .ok_or_else(|| anyhow!("Project {} does not exist.", wrap_yellow(name)))?;

            let Some(task) = project.tasks.get(tasks) else {
                bail!(
                    "Task {} does not exist for project {}.",
                    wrap_yellow(tasks),
                    wrap_yellow(name)
                )
            };
            (task, project.project_path(name)?)
        } else {
            let task = config
                .tasks
                .get(tasks)
                .ok_or_else(|| anyhow!("Task {} does not exist.", wrap_yellow(tasks)))?;
            let cwd = std::env::current_dir().context("Cannot determine current directory.")?;
            (task, cwd)
        };

        let runtime = tokio::runtime::Runtime::new().context("Failed to start async runtime")?;

        lua::bind_task(
            &lua,
            Rc::clone(&config),
            cwd.clone(),
            runtime.handle().clone(),
        )
        .map_err(|error| anyhow!("{error}"))?;

        lua::run_task(&lua, task, cli.project.as_deref(), &cwd, &cli.args)
            .map_err(|error| anyhow!("{error}"))
            .with_context(|| format!("Task {} failed", wrap_yellow(tasks)))?;
        return Ok(());
    }
    bail!("No task was specified.");
}
