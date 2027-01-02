//! Config-time Lua prelude and declaration loading.

use super::Config;
use super::paths::resolve_caller_path;
use crate::project::{Project, Task};
use mlua::{Function, Table};
use std::collections::BTreeMap;
use std::path::Path;

/// Config-time Lua prelude that defines `std.project`, `std.task`, `std.exists`,
/// and `std.import`.
const STD_PRELUDE: &str = include_str!("../lua/std.lua");

/// Install the config API, execute `init.lua`, then resolve its declarations.
pub(super) fn load_lua_config(
    lua: &mlua::Lua,
    config_path: &Path,
    source: &str,
) -> mlua::Result<Config> {
    let declarations = install_config_api(lua)?;

    // `std.import` executes imported files immediately in this same Lua state,
    // appending to the same ordered declarations table.
    lua.load(source)
        .set_name(format!("@{}", config_path.display()))
        .exec()?;

    resolve_declarations(lua, &declarations)
}

/// Install the Lua `std` prelude and return its normalized declaration tables.
///
/// Rust exposes only `resolve_path` and `exists` as private primitives.
/// Task-time `std` helpers (`run`, `script`, `sync`) are installed later by
/// [`crate::lua::bind_task`].
fn install_config_api(lua: &mlua::Lua) -> mlua::Result<Table> {
    let primitives = lua.create_table()?;

    primitives.set(
        "resolve_path",
        lua.create_function(|lua, raw: String| {
            resolve_caller_path(lua, &raw)
                .map(|path| path.to_string_lossy().into_owned())
                .map_err(|error| mlua::Error::RuntimeError(format!("{error:#}")))
        })?,
    )?;

    primitives.set(
        "exists",
        lua.create_function(|_, path: String| Ok(Path::new(&path).exists()))?,
    )?;

    let api: Table = lua
        .load(STD_PRELUDE)
        .set_name("=meikaku-std")
        .call(primitives)?;

    api.get("declarations")
}

/// Build the final [`Config`] from the prelude's normalized declaration tables.
fn resolve_declarations(lua: &mlua::Lua, declarations: &Table) -> mlua::Result<Config> {
    let declared_projects: Table = declarations.get("projects")?;
    let declared_global_tasks: Table = declarations.get("global_tasks")?;
    let declared_project_tasks: Table = declarations.get("project_tasks")?;

    let mut config = Config {
        projects: BTreeMap::new(),
        global_tasks: BTreeMap::new(),
    };

    for pair in declared_projects.pairs::<String, Table>() {
        let (name, metadata) = pair?;
        config.projects.insert(
            name,
            Project {
                url: metadata.get("url")?,
                at: metadata.get("at")?,
                branch: metadata.get("branch")?,
                sync: metadata.get("sync")?,
                tasks: BTreeMap::new(),
            },
        );
    }

    for pair in declared_global_tasks.pairs::<String, Table>() {
        let (name, spec) = pair?;
        let run: Function = spec.get("run")?;
        config.global_tasks.insert(
            name,
            Task {
                run: lua.create_registry_value(run)?,
            },
        );
    }

    for pair in declared_project_tasks.pairs::<String, Table>() {
        let (project_name, tasks) = pair?;
        let project = config.projects.get_mut(&project_name).ok_or_else(|| {
            mlua::Error::RuntimeError(format!("Project `{project_name}` does not exist"))
        })?;
        for task_pair in tasks.pairs::<String, Table>() {
            let (name, spec) = task_pair?;
            let run: Function = spec.get("run")?;
            project.tasks.insert(
                name,
                Task {
                    run: lua.create_registry_value(run)?,
                },
            );
        }
    }

    Ok(config)
}
