use std::process::ExitCode;
mod cli;
mod config;
mod diag;
mod repo;

use cli::Cli;

#[tokio::main]
async fn main() -> ExitCode {
    match Cli::run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{} {err:#}", diag::wrap_red("[ERROR]"));
            ExitCode::FAILURE
        }
    }
}
