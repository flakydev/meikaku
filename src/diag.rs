use anyhow::Result;
use std::fmt::Display;
use std::sync::Arc;
use tokio::{fs::File, io::AsyncWriteExt, sync::Mutex};

/// Writes `output` to a shared log file synchronized by an async mutex.
///
/// Acquires an exclusive lock on `log` before writing to prevent interleaved
/// output from concurrent tasks, then writes the entire byte slice to the file.
///
/// # Errors
///
/// Returns an error if writing to the underlying file fails.
pub async fn write(log: &Arc<Mutex<File>>, output: impl AsRef<[u8]>) -> Result<()> {
    let output = output.as_ref();
    log.lock().await.write_all(output).await?;
    Ok(())
}

#[macro_export]
macro_rules! __warn {
    ($fmt:expr $(, $($arg:tt)*)?) => {
        eprintln!(concat!("{} ", $fmt), $crate::diag::wrap_yellow("[WARN]") $(, $($arg)*)?)
    };
}
pub use __warn as warn;

#[macro_export]
macro_rules! __log {
    ($fmt:expr $(, $($arg:tt)*)?) => {
        eprintln!(concat!("{} ", $fmt), $crate::diag::wrap_blue("[INFO]") $(, $($arg)*)?)
    };
}
pub use __log as log;

pub fn color_wrap(color1: &str, string: impl Display, color2: &str) -> String {
    format!("{color1}{string}{color2}")
}
pub fn wrap_yellow(string: impl Display) -> String {
    color_wrap(YELLOW, string, RESET)
}
pub fn wrap_blue(string: impl Display) -> String {
    color_wrap(BLUE, string, RESET)
}
pub fn wrap_green(string: impl Display) -> String {
    color_wrap(GREEN, string, RESET)
}
pub fn wrap_red(string: impl Display) -> String {
    color_wrap(RED, string, RESET)
}
pub const RESET: &str = "\x1b[0m";
pub const RED: &str = "\x1b[31m";
pub const GREEN: &str = "\x1b[32m";
pub const YELLOW: &str = "\x1b[33m";
pub const BLUE: &str = "\x1b[34m";
