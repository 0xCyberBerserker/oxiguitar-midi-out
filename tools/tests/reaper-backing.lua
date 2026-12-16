-- SPDX-License-Identifier: GPL-3.0-or-later

local project, track, item, take, source = {}, {}, {}, {}, {}
local file = "/practice/voice.wav"
local now, cursor, muted, callback, snapshot
local armed = 0
local transport = 1
local test = {
  CountMediaItems = function() return 1 end,
  GetMediaItem = function() return item end,
  GetActiveTake = function() return take end,
  TakeIsMIDI = function() return false end,
  GetMediaItemTake_Source = function() return source end,
  GetMediaSourceFileName = function() return file end,
  GetMediaItemTake_Track = function() return track end,
  GetMediaTrackInfo_Value = function() return armed end,
  SetMediaTrackInfo_Value = function(_, _, value) muted = value end,
  GetMediaItemInfo_Value = function(_, key) return key == "D_POSITION" and 0 or 120 end,
  ValidatePtr2 = function() return true end,
  time_precise = function() return now end,
  GetPlayPosition2Ex = function() return cursor end,
  SetEditCurPos2 = function(_, value) cursor = value end,
  GetPlayStateEx = function() return transport end,
  Main_OnCommandEx = function(action)
    assert(action == 1007)
    transport = 1
  end,
  defer = function(next) callback = next end,
}
local fs = {open = function()
  return {read = function() return snapshot end, close = function() end}
end}
local scope = setmetatable({reaper = test, io = fs}, {__index = _G})
local bind = assert(loadfile("tools/reaper-backing.lua", "t", scope))()
assert(not bind(project, "/practice/another.wav", "clock"))
armed = 1
assert(not bind(project, file, "clock"))
armed = 0
local start = assert(bind(project, file, "clock"))
assert(muted == 1)
start()
now, cursor, snapshot = 100.02, 20, "100000 23000 1000"
callback()
assert(muted == 0 and math.abs(cursor - 23.02) < .001)
now, snapshot = 100.1, "100100 0 0"
callback()
assert(muted == 1 and transport == 1)
now, snapshot = 100.2, "100200 23080 1000"
callback()
assert(muted == 0 and math.abs(cursor - 23.08) < .001)
now = 100.5
callback()
assert(muted == 1)
now, snapshot, transport = 100.6, "100600 40000 1000", 0
callback()
assert(muted == 0 and cursor == 40 and transport == 1)
print("Backing reload, play, pause, resume and watchdog checks passed.")
