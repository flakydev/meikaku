mod run;
use crate::{colors::wrap_yellow, config::Config};
use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use run::{run_command, run_script};

#[derive(Parser, Debug)]
#[command(name = "meikaku", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Clone the repositories from configuration
    Sync {
        /// Fetch remote for local repositories
        #[arg(short, long)]
        upgrade: bool,
    },
    /// Run scripts and commands
    Run {
        /// Execute shell commands
        #[arg(short, long)]
        command: Option<String>,
        /// Select specific project
        #[arg(short, long)]
        project: Option<String>,
        /// Path to shell script
        #[arg(required_unless_present = "command")]
        path: Option<String>,
        /// Arguments for shell script
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        arg: Vec<String>,
    },
}

/// Ultimate entry for the CLI
impl Cli {
    pub async fn run() -> Result<()> {
        let cli = Self::parse();
        let cfg = Config::load()?;

        match cli.command {
            // -c flag for NuCommand::new()
            Commands::Run {
                path,
                arg,
                project,
                command,
            } => {
                let cwd =
                    &std::env::current_dir().context("Cannot determine current directory.")?;
                // If there's --project or -p
                if let Some(name) = project {
                    // Selected project exists
                    if let Some(p) = cfg.project.get(&name) {
                        // If there's -c
                        if let Some(cmd) = command {
                            let cwd = &p.repo_path(&name)?;
                            run_command(cwd, &cmd)?;
                        }
                        // Path to the script and execution in case
                        // -c is not in use
                        if let Some(path) = path {
                            let cwd = p.repo_path(&name)?;
                            let script_path = cwd.join(&path);
                            run_script(&cwd, &script_path, &arg)?;
                        }
                        return Ok(());
                    }
                    // Selected project does not exist
                    bail!("Project {} does not exist.", wrap_yellow(name));
                }
                // No --p or -p
                // -c used
                if let Some(cmd) = command {
                    run_command(cwd, &cmd)?;
                }
                // -c not used
                if let Some(path) = path {
                    run_script(cwd, path, &arg)?;
                }
            }

            Commands::Sync { upgrade } => {
                let mut handles = Vec::new();
                for (name, repo) in &cfg.project {
                    let name = name.clone();
                    let repo = repo.clone();
                    handles.push(tokio::spawn(async move {
                        let cloned_or_not = repo.clone_if_missing(&name).await?;
                        if !cloned_or_not && upgrade {
                            repo.sync(&name).await?;
                        }
                        Ok::<_, anyhow::Error>(name)
                    }));
                }

                let mut ok = Vec::new();
                let mut errs = Vec::new();
                for h in handles {
                    match h.await {
                        Ok(Ok(name)) => ok.push(name),
                        Ok(Err(e)) => errs.push(e),
                        Err(e) => errs.push(e.into()),
                    }
                }

                if errs.is_empty() {
                    return Ok(());
                }
                let mut list: Vec<anyhow::Error> = Vec::new();
                for e in errs {
                    list.push(e);
                }
                bail!(
                    "Failed to clone {}",
                    list.iter().map(wrap_yellow).collect::<Vec<_>>().join(", ")
                );
            }
        }
        Ok(())
    }
}
