-- meikaku configuration (~/.config/meikaku/init.lua)
--
-- Run a project task with: mei <task> -p <project> [args...]
-- Without -p, only global `meikaku.task({}, ...)` tasks are available and run in the current directory.
--
-- Split config across files with std.import (relative to ~/.config/meikaku; also ~ and absolute):
-- if std.exists("projects.lua") then std.import("projects.lua") end
--
-- Declare projects before tasks that reference them.

meikaku.project("default", {
  url = "https://example.com/to/project.git",
  at = "/path/to/projects", -- checkout path is <at>/<project name>
  branch = "main",
  sync = true, -- optional; false skips fetching an existing checkout
})

-- Global task: empty project list. Run in the current directory without -p.
meikaku.task({}, "sync", {
  run = function()
    -- std.sync(projects, concurrency, upgrade?)
    -- concurrency 0 = all at once; upgrade true fetches existing checkouts.
    std.sync({ "default" }, 4, false)
  end,
})

-- Project task: bind it to one or more declared projects.
-- `ctx` is derived for each run:
--   ctx.name  project name when invoked with -p
--   ctx.cwd   project checkout directory
--   ctx.args  CLI arguments after the task (1-indexed array)
meikaku.task({ "default" }, "greet", {
  run = function(ctx)
    local target = ctx.args[1] or "world"
    -- Run a command directly (no shell); stdio is inherited.
    std.run({ "echo", "hello " .. target .. " from " .. ctx.name })
  end,
})

meikaku.task({ "default" }, "build", {
  run = function(ctx)
    local argv = { "cargo", "build" }
    if #ctx.args == 0 then
      -- Default when called as `mei build -p default`.
      table.insert(argv, "--profile")
      table.insert(argv, "dev")
    else
      -- Forward args, e.g. `mei build -p default --release --verbose`.
      for _, arg in ipairs(ctx.args) do
        table.insert(argv, arg)
      end
    end
    std.run(argv)
  end,
})

meikaku.task({ "default" }, "check", {
  run = function(ctx)
    -- Run a script relative to ctx.cwd; the argument list is optional.
    std.script("scripts/check.sh", ctx.args)
  end,
})
