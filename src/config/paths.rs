//! Path resolution for config files, imports, and project checkouts.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Return the meikaku config directory: `~/.config/meikaku`.
pub(super) fn config_dir() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("Cannot determine config directory")?
        .join("meikaku"))
}

/// Expand `raw` and resolve relative paths against `base`.
fn resolve_path(base: &Path, raw: &str) -> Result<PathBuf> {
    let expanded = shellexpand::full(raw).with_context(|| format!("Could not expand `{raw}`"))?;
    let path = Path::new(expanded.as_ref());
    Ok(if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    })
}

/// Expand `raw` and resolve relative paths against the meikaku config directory.
pub fn resolve_config_path(raw: &str) -> Result<PathBuf> {
    resolve_path(&config_dir()?, raw)
}

/// Expand `raw` and resolve relative paths against the calling Lua file's directory.
pub(super) fn resolve_caller_path(lua: &mlua::Lua, raw: &str) -> Result<PathBuf> {
    let mut level = 0;
    let base = loop {
        let source = lua.inspect_stack(level, |debug| {
            debug.source().source.map(std::borrow::Cow::into_owned)
        });
        let Some(source) = source else {
            break config_dir()?;
        };
        if let Some(path) = source.as_deref().and_then(|s| s.strip_prefix('@')) {
            let Some(parent) = Path::new(path).parent() else {
                break config_dir()?;
            };
            break parent.to_path_buf();
        }
        level += 1;
    };
    resolve_path(&base, raw)
}
