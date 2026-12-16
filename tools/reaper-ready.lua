-- Run after the project and any optional startup script in a dedicated receiver.
local r = reaper
local expected = assert(os.getenv("OXI_REAPER_PROJECT"))
local expected_tracks = assert(tonumber(os.getenv("OXI_REAPER_TRACKS")))
local directory = assert(os.getenv("RUNTIME_DIRECTORY"))
local invocation = assert(os.getenv("INVOCATION_ID"))
assert(#invocation == 32 and not invocation:find("[^0-9a-f]"))
local timeout = assert(tonumber(os.getenv("OXI_REAPER_READY_TIMEOUT") or "300"))

local function marker(phase)
  return directory .. "/" .. phase .. "-" .. invocation
end

local function publish(phase, detail)
  local path = marker(phase)
  local file = assert(io.open(path .. ".tmp", "w"))
  assert(file:write(phase, "\n", detail, "\n"))
  assert(file:close())
  assert(os.rename(path .. ".tmp", path))
end

local function missing_instrument(track)
  for fx = 0, r.TrackFX_GetCount(track) - 1 do
    local _, name = r.TrackFX_GetFXName(track, fx, "")
    -- A missing Gojira instance keeps its name and only REAPER's three host
    -- parameters. Bypassed or offline FX, and other instruments, are user choices.
    if name:lower():find("archetype gojira", 1, true) and r.TrackFX_GetEnabled(track, fx)
        and not r.TrackFX_GetOffline(track, fx) and r.TrackFX_GetNumParams(track, fx) <= 3 then
      return name
    end
  end
end

local function sample_counters(project)
  local counters = {}
  for i = 0, expected_tracks - 1 do
    local track = r.GetTrack(project, i)
    if r.GetMediaTrackInfo_Value(track, "I_FXEN") > 0 and
        r.GetMediaTrackInfo_Value(track, "B_MUTE") == 0 then
      for fx = 0, r.TrackFX_GetCount(track) - 1 do
        local _, name = r.TrackFX_GetFXName(track, fx, "")
        if name:lower():find("sfizz", 1, true) and r.TrackFX_GetEnabled(track, fx)
            and not r.TrackFX_GetOffline(track, fx) then
          local found = 0
          for param = 0, r.TrackFX_GetNumParams(track, fx) - 1 do
            local _, label = r.TrackFX_GetParamName(track, fx, param, "")
            if label == "Number of regions" or label == "Number of samples" then
              counters[#counters + 1] = {track = track, fx = fx, param = param}
              found = found + 1
              if found == 2 then break end
            end
          end
        end
      end
    end
  end
  return counters
end

local function samples_loaded(counters)
  for _, counter in ipairs(counters) do
    if r.TrackFX_GetParam(counter.track, counter.fx, counter.param) < 1 then return false end
  end
  return true
end

local prime_mode = os.getenv("OXI_REAPER_PRIME_EMPTY")
local backing_source = os.getenv("OXI_REAPER_BACKING_SOURCE")
local guitar_source = os.getenv("OXI_REAPER_GUITAR_INPUT") or ""
local sync_backing

local function ready()
  if sync_backing then sync_backing() end
  publish("ready", expected)
end

local function safe_for_monitoring(project)
  if r.CountMediaItems(project) ~= (sync_backing and 1 or 0) then return false end
  for i = 0, r.CountTracks(project) - 1 do
    local track = r.GetTrack(project, i)
    if r.GetMediaTrackInfo_Value(track, "I_RECARM") > 0 then
      local input = r.GetMediaTrackInfo_Value(track, "I_RECINPUT")
      local guitar = guitar_source ~= "" and input == 1
      if r.GetMediaTrackInfo_Value(track, "I_RECMODE") ~= 2
          or (input < 4096 and not guitar) then return false end
    end
  end
  return true
end

local function prime_empty_project(project, cycle, deadline, cursor)
  local active, filename = r.EnumProjects(-1, "")
  if active ~= project or filename ~= expected then
    publish("error", "The receiver project changed during startup.")
    return
  end
  if r.GetPlayStateEx(project) ~= 0 or not safe_for_monitoring(project) then
    ready()
    return
  end
  if r.time_precise() >= deadline then publish("error", "Receiver startup timed out."); return end
  local counters = sample_counters(project)
  -- Start playback without the record/toggle behavior of the space bar.
  r.Main_OnCommandEx(1007, 0, project)
  local previous
  local advanced = 0
  local stopping = false
  local function check_transport()
    if not r.ValidatePtr(project, "ReaProject*") then
      publish("error", "The receiver project closed during startup.")
      return
    end
    local state = r.GetPlayStateEx(project)
    if state == 0 and previous ~= nil then
      if r.GetCursorPositionEx(project) ~= cursor then
        r.SetEditCurPos2(project, cursor, false, false)
      end
      if not stopping then
        publish("error", "REAPER stopped before its sampled instruments were ready.")
      elseif cycle == 1 then
        -- Both cold starts must complete before we admit the first external note.
        r.defer(function() prime_empty_project(project, 2, deadline, cursor) end)
      else
        ready()
      end
      return
    end
    if state ~= 0 and state ~= 1 then
      publish("error", "The receiver transport changed during startup.")
      return
    end
    if r.time_precise() >= deadline then
      if state == 1 then r.OnStopButtonEx(project) end
      r.SetEditCurPos2(project, cursor, false, false)
      publish("error", "REAPER did not complete its empty playback cycle.")
      return
    end
    if state == 1 and not stopping then
      local position = r.GetPlayPosition2Ex(project)
      if previous then advanced = advanced + math.max(0, position - previous) end
      previous = position
      -- A short cold cycle can leave both samplers silent on the first MIDI note.
      if advanced >= 4.1 and samples_loaded(counters) then
        if cycle == 2 and prime_mode == "2" and safe_for_monitoring(project) then
          -- Some plugins accept live MIDI only while the host transport runs.
          ready()
          return
        end
        stopping = true
        r.OnStopButtonEx(project)
      end
    end
    r.defer(check_transport)
  end
  check_transport()
end

local loaded = false
local function check()
  if loaded then
    local routed = io.open(marker("routed"), "r")
    if not routed then r.defer(check); return end
    routed:close()
  end
  local project, file = r.EnumProjects(-1, "")
  if file ~= expected or r.CountTracks(project) ~= expected_tracks or
      r.Audio_IsRunning() <= 0 or r.GetNumAudioOutputs() < 1 then
    if loaded then publish("error", "The project or audio engine changed while connecting MIDI.")
    else r.defer(check) end
    return
  end
  local monitored = 0
  for i = 0, expected_tracks - 1 do
    local track = r.GetTrack(project, i)
    local missing = missing_instrument(track)
    if missing then
      publish("error", "Unavailable receiver FX: " .. missing)
      return
    end
    if r.GetMediaTrackInfo_Value(track, "I_RECARM") > 0
        and r.GetMediaTrackInfo_Value(track, "I_RECMON") > 0
        and r.GetMediaTrackInfo_Value(track, "I_RECINPUT") >= 4096 then
      monitored = monitored + 1
    end
  end
  if monitored == 0 then
    publish("error", "The project has no monitored MIDI input tracks.")
  elseif not loaded then
    if backing_source and backing_source ~= "" then
      local bind = dofile(assert(os.getenv("OXI_REAPER_BACKING_SCRIPT")))
      sync_backing = bind(project, backing_source, assert(os.getenv("OXI_REAPER_PLAYBACK_CLOCK")))
      if not sync_backing then
        publish("error", "Expected a single, unarmed backing track at the start of the receiver.")
        return
      end
    end
    publish("loaded", expected)
    loaded = true
    r.defer(check)
  elseif prime_mode == "1" or prime_mode == "2" then
    prime_empty_project(project, 1, r.time_precise() + timeout, r.GetCursorPositionEx(project))
  else
    ready()
  end
end

r.defer(check)
