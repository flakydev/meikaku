use std::process::ExitCode;
mod cli;
mod colors;
mod config;
mod repo;

use cli::Cli;

#[tokio::main]
async fn main() -> ExitCode {
    match Cli::run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{} {err:#}", colors::wrap_red("[ERROR]"));
            ExitCode::FAILURE
        }
    }
}
