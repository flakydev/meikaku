//! Command-line interface and task dispatch.

pub mod run;

use crate::diag::wrap_yellow;
use crate::lua::Lua;
use anyhow::{Context, Result, anyhow, bail};
use clap::Parser;
use std::rc::Rc;

/// Run a configured task, optionally inside a project.
#[derive(Parser, Debug)]
#[command(name = "meikaku", version, about)]
pub struct Cli {
    /// Name of the task to execute.
    pub(crate) task: String,

    /// Execute the task in this project's checkout.
    #[arg(short, long)]
    pub(crate) project: Option<String>,

    /// Arguments forwarded to the task as `ctx.args`.
    #[arg(allow_hyphen_values = true)]
    pub(crate) args: Vec<String>,
}

impl Cli {
    /// Load the Lua configuration and execute the requested task.
    pub(crate) fn run() -> Result<()> {
        let cli = Self::parse();
        let lua = Lua::new();
        let config = Rc::new(lua.load_config()?);

        let (task, cwd) = if let Some(name) = &cli.project {
            let project = config
                .projects
                .get(name)
                .ok_or_else(|| anyhow!("Project {} does not exist.", wrap_yellow(name)))?;

            let Some(task) = project
                .tasks
                .get(&cli.task)
                .or_else(|| config.tasks.get(&cli.task))
            else {
                bail!(
                    "Task {} does not exist for project {}.",
                    wrap_yellow(&cli.task),
                    wrap_yellow(name)
                )
            };
            (task, project.project_path(name)?)
        } else {
            let task = config
                .tasks
                .get(&cli.task)
                .ok_or_else(|| anyhow!("Task {} does not exist.", wrap_yellow(&cli.task)))?;
            let cwd = std::env::current_dir().context("Cannot determine current directory.")?;
            (task, cwd)
        };

        let runtime = tokio::runtime::Runtime::new().context("Failed to start async runtime")?;
        lua.register(Rc::clone(&config), cwd.clone(), runtime.handle().clone())?;

        lua.run_task(task, cli.project.as_deref(), &cwd, &cli.args)
            .with_context(|| format!("Task {} failed", wrap_yellow(&cli.task)))
    }
}
