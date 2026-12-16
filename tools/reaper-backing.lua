-- SPDX-License-Identifier: GPL-3.0-or-later

local r = reaper

-- Only the single configured backing item may share the monitoring session.
return function(project, source, clock)
  if r.CountMediaItems(project) ~= 1 then return nil end
  local item = r.GetMediaItem(project, 0)
  local take = item and r.GetActiveTake(item)
  if not take or r.TakeIsMIDI(take) or r.GetMediaItemInfo_Value(item, "D_POSITION") ~= 0 or
      r.GetMediaSourceFileName(r.GetMediaItemTake_Source(take), "") ~= source then return nil end
  local track = r.GetMediaItemTake_Track(take)
  if r.GetMediaTrackInfo_Value(track, "I_RECARM") ~= 0 then return nil end
  r.SetMediaTrackInfo_Value(track, "B_MUTE", 1)

  return function()
    local following = false
    local last = -1
    local length = r.GetMediaItemInfo_Value(item, "D_LENGTH")

    local function follow()
      if not r.ValidatePtr2(project, track, "MediaTrack*") then return end
      local now = r.time_precise()
      local file = io.open(clock, "r")
      local stamp, position, speed
      if file then
        local line = file:read("*l") or ""
        stamp, position, speed = line:match("^(%d+) (%d+) (%d+)$")
        file:close()
      end
      stamp, position, speed = tonumber(stamp), tonumber(position), tonumber(speed)
      local elapsed = stamp and (now - stamp / 1000)
      if elapsed and elapsed >= -.02 and elapsed <= .22 and speed == 1000 and position / 1000 < length then
        if stamp ~= last then
          local target = math.max(0, position / 1000 + elapsed)
          local state = r.GetPlayStateEx(project)
          if state == 0 then
            r.SetEditCurPos2(project, target, false, false)
            r.Main_OnCommandEx(1007, 0, project)
          elseif state == 1 and (not following or math.abs(r.GetPlayPosition2Ex(project) - target) > .25) then
            r.SetEditCurPos2(project, target, false, true)
          end
          if not following and r.GetPlayStateEx(project) == 1 then
            r.SetMediaTrackInfo_Value(track, "B_MUTE", 0)
            following = true
          elseif following and r.GetPlayStateEx(project) ~= 1 then
            r.SetMediaTrackInfo_Value(track, "B_MUTE", 1)
            following = false
          end
          last = stamp
        end
      elseif following then
        -- Keep the host running so KONTRA is ready for the next MIDI note.
        r.SetMediaTrackInfo_Value(track, "B_MUTE", 1)
        following = false
      end
      r.defer(follow)
    end
    r.defer(follow)
  end
end
