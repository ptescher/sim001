-- Tests of the FLTMODE widget. Lua 5.3 (the radio's version) runs them: `lua test.lua` in this
-- folder. The radio does not need this file.
local values, now, said, drawn = {}, 0, {}, {}
XXLSIZE, DBLSIZE, MIDSIZE, SMLSIZE, CENTER, CUSTOM_COLOR, BOOL = 1, 2, 4, 8, 16, 32, 0
local heights = { [XXLSIZE] = 64, [DBLSIZE] = 32, [MIDSIZE] = 24, [0] = 18, [SMLSIZE] = 14 }
function getValue(n) return values[n] end
function getTime() return now end
function playFile(f) said[#said + 1] = f end
lcd = {
  RGB = function(r, g, b) return r * 65536 + g * 256 + b end,
  setColor = function() end,
  sizeText = function(s, size) return #s * heights[size] * 6 // 10, heights[size] end,
  drawFilledRectangle = function() end,
  drawText = function(x, y, s, flags)
    drawn[#drawn + 1] = s
    assert(math.type(x) == "integer" and math.type(y) == "integer", "the radio takes whole pixels only")
    assert(y >= 0, "off the zone")
  end,
}

local widget = assert(loadfile("main.lua"))()

local function set(ch5, ch6, ch8)
  values.ch5, values.ch6, values.ch8 = (ch5 - 1500) * 2, (ch6 - 1500) * 2, (ch8 - 1500) * 2
end
local function start(w, h, voice)
  said, now, SIM001FC_TELEMETRY, values.FM = {}, 1000, nil, 0
  return widget.create({ x = 0, y = 0, w = w or 480, h = h or 260 }, { Voice = voice or 1 })
end
local function shows(w, want)
  drawn = {}
  widget.refresh(w)
  local got = table.concat(drawn, "|")
  assert(got == want, "shows " .. got .. ", not " .. want)
end
local function wait(w, ticks)
  for _ = 1, ticks do now = now + 1; widget.background(w) end
end
local function spoke(want)
  local got = table.concat(said, " ")
  assert(got == want, "said '" .. got .. "', not '" .. want .. "'")
end

-- The stock ranges, from the channels.
local w = start()
for ch6, mode in pairs({ [988] = "ANGLE", [1000] = "ANGLE", [1299] = "ANGLE", [1300] = "HORIZON", [1500] = "HORIZON",
  [1699] = "HORIZON", [1700] = "ACRO", [2012] = "ACRO" }) do
  set(1000, ch6, 1000)
  shows(w, mode .. "|SWITCHES|ARM SWITCH OFF")
end
set(1700, 1000, 1000); shows(w, "ANGLE|SWITCHES|ARM SWITCH ON")
set(1699, 1000, 2000); shows(w, "ANGLE|SWITCHES|ARM SWITCH OFF  BEEPER")

-- It speaks when the mode changes, and not at the start or for a mode the switch only passes.
w = start()
set(1000, 1000, 1000); wait(w, 100); spoke("")
set(1000, 1500, 1000); wait(w, 10); set(1000, 2000, 1000); wait(w, 100); spoke("fm-acr.wav")
set(1000, 1500, 1000); wait(w, 100); set(1000, 1000, 1000); wait(w, 100); spoke("fm-acr.wav fm-hor.wav fm-ang.wav")
w = start(480, 260, 0)
wait(w, 100); set(1000, 2000, 1000); wait(w, 100); spoke("")

-- The drone's own word comes first, then the sim's.
w = start()
set(2000, 1000, 1000)
SIM001FC_TELEMETRY = { mode = "HOR", armed = false, last = now, frames = 3 }
shows(w, "HORIZON|SIM|DISARMED")
for fm, want in pairs({ ANGL = "ANGLE|DRONE|ARMED", ["ANGL*"] = "ANGLE|DRONE|DISARMED", ["HOR!"] = "HORIZON|DRONE|NOT READY TO ARM",
  AIR = "ACRO|DRONE|ARMED", ["ACRO*"] = "ACRO|DRONE|DISARMED", ["!FS!"] = "FAILSAFE|DRONE|ARMED", ["RTH?"] = "RTH|DRONE|NOT READY TO ARM" }) do
  values.FM = fm
  shows(w, want)
end
-- The sensor is 0 when the link is gone, and the sim's word goes stale.
values.FM = 0; shows(w, "HORIZON|SIM|DISARMED")
now = now + 200; shows(w, "ANGLE|SWITCHES|ARM SWITCH ON")

-- A zone with an odd size.
w = start(387, 171)
set(1000, 1500, 1000); shows(w, "HORIZON|SWITCHES|ARM SWITCH OFF")

-- A small zone has room for the mode alone.
w = start(100, 40)
set(1000, 1500, 1000); shows(w, "HORIZON")
print("FLTMODE: all passed")
