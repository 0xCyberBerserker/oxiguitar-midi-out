-- Run from the repository root with: lua tools/tests/reaper-ready.lua
local script = "tools/reaper-ready.lua"
local project = "/example/practice.rpp"
local runtime = "/runtime"
local invocation = string.rep("a", 32)

local function marker(phase)
  return runtime .. "/" .. phase .. "-" .. invocation
end

local function receiver(opt_in, guitar_source)
  local test = {
    files = {}, queue = {}, items = 0, transport = 0, cursor = 12,
    position = 12, now = 0, starts = 0, stops = 0, regions = 9039,
    samples = 1308, input = 4098, record_mode = 2,
  }
  local vars = {
    OXI_REAPER_PROJECT = project, OXI_REAPER_TRACKS = "2",
    OXI_REAPER_PRIME_EMPTY = type(opt_in) == "string" and opt_in or (opt_in and "1" or "0"),
    OXI_REAPER_READY_TIMEOUT = "30",
    OXI_REAPER_GUITAR_INPUT = guitar_source,
    INVOCATION_ID = invocation, RUNTIME_DIRECTORY = runtime,
  }
  local api = {
    EnumProjects = function() return 1, project end,
    CountTracks = function() return 2 end,
    GetTrack = function(_, i) return i end,
    Audio_IsRunning = function() return 1 end,
    GetNumAudioOutputs = function() return 2 end,
    CountMediaItems = function() return test.items end,
    TrackFX_GetCount = function(track) return track == 0 and 1 or 0 end,
    TrackFX_GetFXName = function() return true, "LV2i: sfizz" end,
    TrackFX_GetEnabled = function() return true end,
    TrackFX_GetOffline = function() return false end,
    TrackFX_GetNumParams = function() return 2 end,
    TrackFX_GetParamName = function(_, _, index)
      return true, index == 0 and "Number of regions" or "Number of samples"
    end,
    TrackFX_GetParam = function(_, _, index)
      if index == 0 then return test.regions end
      return test.samples
    end,
    GetMediaTrackInfo_Value = function(track, key)
      if key == "I_RECINPUT" then return track == 0 and 4097 or test.input end
      if key == "I_RECMODE" then return track == 0 and 2 or test.record_mode end
      if key == "B_MUTE" then return test.mute or 0 end
      assert(key == "I_RECARM" or key == "I_RECMON" or key == "I_FXEN", key)
      return 1
    end,
    GetCursorPositionEx = function() return test.cursor end,
    SetEditCurPos2 = function(_, pos, move_view, seek)
      assert(not move_view and not seek)
      test.cursor = pos
    end,
    ValidatePtr = function() return true end,
    GetPlayStateEx = function() return test.transport end,
    GetPlayPosition2Ex = function() return test.position end,
    time_precise = function() return test.now end,
    Main_OnCommandEx = function(command, _, id)
      assert(command == 1007 and id == 1 and test.transport == 0)
      test.starts = test.starts + 1
    end,
    OnStopButtonEx = function() test.stops = test.stops + 1 end,
    defer = function(callback) table.insert(test.queue, callback) end,
  }
  local mock_os = {
    getenv = function(name) return vars[name] end,
    rename = function(from, to)
      test.files[to] = assert(test.files[from])
      test.files[from] = nil
      return true
    end,
  }
  local mock_io = {
    open = function(path, mode)
      if mode == "r" and not test.files[path] then return nil end
      return {
        write = function(_, ...) test.files[path] = table.concat({...}); return true end,
        close = function() return true end,
      }
    end,
  }
  local scope = setmetatable({reaper = api, os = mock_os, io = mock_io}, {__index = _G})
  assert(loadfile(script, "t", scope))()
  function test:step()
    assert(#self.queue == 1, "expected one pending callback")
    table.remove(self.queue, 1)()
  end
  function test:route()
    self.files[marker("routed")] = true
    self:step()
  end
  function test:audio()
    self.transport, self.position = 1, 12
    self:step()
    self.position, self.cursor = 16.11, 16.11
    self:step()
  end
  function test:stop()
    self.transport = 0
    self:step()
  end
  return test
end

local practice = receiver(true)
practice:step()
assert(practice.files[marker("loaded")] and practice.starts == 0)
practice.files[runtime .. "/routed-" .. string.rep("b", 32)] = true
practice:step()
assert(practice.starts == 0)
practice:route()
assert(practice.starts == 1)
practice.transport = 1
practice:step()
practice.position = 12.2
practice:step()
assert(practice.stops == 0)
practice.samples, practice.position = 0, 16.11
practice:step()
assert(practice.stops == 0)
practice.samples = 1308
practice:step()
assert(practice.stops == 1 and not practice.files[marker("ready")])
practice:stop()
practice:step()
assert(practice.starts == 2 and not practice.files[marker("ready")])
practice:audio()
assert(practice.stops == 2 and not practice.files[marker("ready")])
practice:stop()
assert(practice.cursor == 12 and practice.files[marker("ready")] == "ready\n" .. project .. "\n")

local running = receiver("2")
running:step()
running:route()
running:audio()
running:stop()
running:step()
running:audio()
assert(running.files[marker("ready")] and running.starts == 2 and running.stops == 1)
assert(running.transport == 1)

local guitar = receiver("2", "interface:capture_FR")
guitar.input = 1
guitar:step()
guitar:route()
assert(guitar.starts == 1)

local muted = receiver("2")
muted.mute, muted.samples = 1, 0
muted:step()
muted:route()
muted:audio()
muted:stop()
muted:step()
muted:audio()
assert(muted.files[marker("ready")] and muted.transport == 1)

for _, change in ipairs({
  function(t) t.items = 1 end, function(t) t.transport = 1 end,
  function(t) t.transport = 2 end, function(t) t.transport = 5 end,
  function(t) t.input = 0 end, function(t) t.record_mode = 0 end,
}) do
  local custom = receiver(true)
  custom:step()
  change(custom)
  custom:route()
  assert(custom.files[marker("ready")] and custom.starts == 0 and custom.stops == 0)
end
local unmarked = receiver(false)
unmarked:step()
unmarked:route()
assert(unmarked.files[marker("ready")] and unmarked.starts == 0)

local late = receiver(true)
late:step()
late:route()
late.now = 29
late:audio()
late:stop()
late:step()
late.transport, late.now = 1, 31
late:step()
assert(late.files[marker("error")] and not late.files[marker("ready")] and late.stops == 2)

local changed = receiver(true)
changed:step()
changed:route()
changed:audio()
changed:stop()
changed.items = 1
changed:step()
assert(changed.files[marker("ready")] and changed.starts == 1)
print("REAPER startup checks passed.")
