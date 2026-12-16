-- Only for the private QA receiver. Observe meters without recording or transport.
local r = reaper
local project = r.EnumProjects(-1, "")
local runtime = assert(os.getenv("XDG_RUNTIME_DIR"), "Missing XDG_RUNTIME_DIR")
local path = runtime .. "/oxiguitar-midi-out-qa.tsv"
local tracks = {}
for i = 0, r.CountTracks(project) - 1 do
  local tr = r.GetTrack(project, i)
  local _, name = r.GetTrackName(tr)
  local fx = {}
  for index = 0, r.TrackFX_GetCount(tr) - 1 do
    local _, fx_name = r.TrackFX_GetFXName(tr, index, "")
    fx[#fx + 1] = string.format("%s [%d]", fx_name, r.TrackFX_GetNumParams(tr, index))
  end
  tracks[#tracks + 1] = {track=tr, name=name, fx=table.concat(fx, " + "), peak=0}
end

local last_write = 0
local function measure()
  if not r.ValidatePtr2(project, tracks[1].track, "MediaTrack*") then return end
  for _, channel in ipairs(tracks) do
    local tr = channel.track
    if not r.ValidatePtr2(project, tr, "MediaTrack*") then return end
    channel.level = math.max(r.Track_GetPeakInfo(tr, 0), r.Track_GetPeakInfo(tr, 1))
    channel.peak = math.max(channel.peak, channel.level)
  end
  local now = r.time_precise()
  if now - last_write >= 0.2 then
    local out = assert(io.open(path .. ".tmp", "w"))
    out:write(string.format("transport=%d rate=%.3f items=%d\n", r.GetPlayStateEx(project),
      r.Master_GetPlayRate(project), r.CountMediaItems(project)))
    out:write("track\tcurrent\tmaximum\tinput\trecord_mode\tplugins [parameters]\n")
    for _, channel in ipairs(tracks) do
      out:write(string.format("%s\t%.6f\t%.6f\t%d\t%d\t%s\n", channel.name, channel.level,
        channel.peak, r.GetMediaTrackInfo_Value(channel.track, "I_RECINPUT"),
        r.GetMediaTrackInfo_Value(channel.track, "I_RECMODE"), channel.fx))
    end
    out:close()
    assert(os.rename(path .. ".tmp", path))
    last_write = now
  end
  r.defer(measure)
end
if #tracks > 0 then measure() end
