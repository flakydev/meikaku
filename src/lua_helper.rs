//! Small Lua helpers shared by config and task bindings.

use mlua::{FromLuaMulti, IntoLuaMulti, Lua, MaybeSend, Result, Table};

/// Bind a Rust callback as `name` on `table`.
pub fn set_function<A, R>(
    lua: &Lua,
    table: &Table,
    name: &str,
    callback: impl Fn(&Lua, A) -> Result<R> + MaybeSend + 'static,
) -> Result<()>
where
    A: FromLuaMulti,
    R: IntoLuaMulti,
{
    table.set(name, lua.create_function(callback)?)
}

/// Read a Lua table's sequence entries as strings.
pub fn string_list(table: &Table) -> Result<Vec<String>> {
    table.sequence_values::<String>().collect()
}
