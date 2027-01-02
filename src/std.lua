local primitives = ...

local projects = {}
local global_tasks = {}
local project_tasks = {}
local std = {}

local function validate_project(name, metadata)
  if type(metadata) ~= "table" then
    return nil, "Project `" .. name .. "` metadata must be a table"
  end
  for key in pairs(metadata) do
    if key ~= "url" and key ~= "at" and key ~= "branch" and key ~= "sync" then
      return nil, "Unknown field `" .. tostring(key) .. "` in project `" .. name .. "`"
    end
  end

  local normalized = {}
  for _, field in ipairs({ "url", "at", "branch" }) do
    local value = metadata[field]
    if value == nil then
      return nil, "project `" .. name .. "` is missing `" .. field .. "`"
    end
    if type(value) ~= "string" then
      return nil, "project `" .. name .. "` field `" .. field .. "` must be a string"
    end
    normalized[field] = value
  end

  local sync = metadata.sync
  if sync ~= nil then
    if type(sync) ~= "boolean" then
      return nil, "project `" .. name .. "` field `sync` must be a boolean"
    end
    normalized.sync = sync
  end

  return normalized
end

local function validate_task(name, spec)
  if type(spec) ~= "table" then
    return nil, "Task `" .. name .. "` spec must be a table"
  end
  for key in pairs(spec) do
    if key ~= "run" then
      return nil, "Unknown field `" .. tostring(key) .. "` in task `" .. name .. "`"
    end
  end

  local run = spec.run
  if run == nil then
    return nil, "Task `" .. name .. "` is missing `run`"
  end
  if type(run) ~= "function" then
    return nil, "Task `" .. name .. "` field `run` must be a function"
  end

  return { run = run }
end

function std.project(name, metadata)
  if type(name) ~= "string" then
    error("Project name must be a string", 2)
  end
  if projects[name] ~= nil then
    error("Project `" .. name .. "` is defined more than once", 2)
  end

  local normalized, err = validate_project(name, metadata)
  if normalized == nil then
    error(err, 2)
  end
  projects[name] = normalized
end

function std.task(targets, name, spec)
  if type(name) ~= "string" then
    error("Task name must be a string", 2)
  end
  if type(targets) ~= "table" then
    error("Task `" .. name .. "` projects must be a table", 2)
  end

  local project_names = {}
  for _, project_name in ipairs(targets) do
    if type(project_name) ~= "string" then
      error("Task `" .. name .. "` project names must be strings", 2)
    end
    project_names[#project_names + 1] = project_name
  end

  local normalized, err = validate_task(name, spec)
  if normalized == nil then
    error(err, 2)
  end

  if #project_names == 0 then
    if global_tasks[name] ~= nil then
      error("Task `" .. name .. "` is defined more than once", 2)
    end
    global_tasks[name] = normalized
    return
  end

  for _, project_name in ipairs(project_names) do
    if projects[project_name] == nil then
      error("Task `" .. name .. "` references unknown project `" .. project_name .. "`", 2)
    end
    local tasks = project_tasks[project_name]
    if tasks == nil then
      tasks = {}
      project_tasks[project_name] = tasks
    end
    if tasks[name] ~= nil then
      error("Task `" .. name .. "` is defined more than once", 2)
    end
    tasks[name] = normalized
  end
end

function std.exists(path)
  return primitives.exists(primitives.resolve_path(path))
end

function std.import(path)
  local resolved = primitives.resolve_path(path)
  local chunk, err = loadfile(resolved, "t", _G)
  if not chunk then
    error("Cannot import `" .. resolved .. "`: " .. tostring(err), 2)
  end
  return chunk()
end

_G.std = std

return {
  declarations = {
    projects = projects,
    global_tasks = global_tasks,
    project_tasks = project_tasks,
  },
}
