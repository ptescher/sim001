-- The flight mode of a Betaflight quadcopter with its stock switches (the Air65 II), large, and
-- spoken when it changes. Copy this folder to WIDGETS on the SD card, and choose FLTMODE for a zone
-- of a main view of the model.
--
-- It shows, from the first of these that there is:
--   DRONE     what Betaflight says: the FM telemetry sensor (ExpressLRS, telemetry on);
--   SIM       what sim001 says on the USB cable in serial mode, if the SIM001FC widget runs too;
--   SWITCHES  what the model sends: CH5 (arm), CH6 (mode) and CH8 (beeper). This is all there is
--             in USB joystick mode. It goes by the channels, not the switches: CH6 locked low is
--             ANGLE wherever SB is.
-- The ranges are the stock ones, and those of src/betaflight.rs; change them together.

local NAMES = { ANGL = "ANGLE", HOR = "HORIZON", ACRO = "ACRO", AIR = "ACRO", ["!FS!"] = "FAILSAFE" }
local VOICES = { ANGLE = "fm-ang.wav", HORIZON = "fm-hor.wav", ACRO = "fm-acr.wav" }
local SETTLE = 30                                       -- 10 ms ticks: SB passes HORIZON on its way to ACRO

-- A channel in microseconds.
local function us(name)
  return 1500 + (getValue(name) or -1024) / 2
end

local function on(name)
  local v = us(name)
  return v >= 1700 and v < 2100
end

local function channelMode()
  local v = us("ch6")
  if v >= 900 and v < 1300 then return "ANGLE" end
  if v >= 1300 and v < 1700 then return "HORIZON" end
  return "ACRO"
end

-- The mode, the arming, and where they are from.
local function read()
  local fm = getValue("FM")
  if type(fm) == "string" and fm ~= "" then
    -- Disarmed, Betaflight puts a mark after the mode: * is ready to arm, and ! and ? are not.
    local mode, mark = fm, ""
    if fm ~= "!FS!" then mode, mark = string.match(fm, "^(.-)([%*!%?]?)$") end
    local arm = mark == "" and "ARMED" or mark == "*" and "DISARMED" or "NOT READY TO ARM"
    return NAMES[mode] or mode, arm, "DRONE"
  end
  local t = SIM001FC_TELEMETRY
  if t and t.frames > 0 and getTime() - t.last < 200 then
    return NAMES[t.mode] or t.mode, t.armed and "ARMED" or "DISARMED", "SIM"
  end
  return channelMode(), on("ch5") and "ARM SWITCH ON" or "ARM SWITCH OFF", "SWITCHES"
end

-- Reads the state, and says the mode once it has settled on another one.
local function tick(w)
  local now = getTime()
  w.mode, w.arm, w.from = read()
  if w.mode ~= w.seen then w.seen, w.since = w.mode, now end
  if now - w.since >= SETTLE and w.mode ~= w.said then
    local file = VOICES[w.mode]
    if w.said and file and w.options.Voice ~= 0 then playFile(file) end
    w.said = w.mode
  end
end

local function create(zone, options)
  return { zone = zone, options = options, since = 0 }
end

local function update(w, options) w.options = options end

local function text(x, y, str, flags, color)
  lcd.setColor(CUSTOM_COLOR, color)
  lcd.drawText(x, y, str, flags + CUSTOM_COLOR)
end

-- The largest size in which `str` fits the box.
local function fit(str, width, height)
  for _, size in ipairs({ XXLSIZE, DBLSIZE, MIDSIZE, 0 }) do
    local tw, th = lcd.sizeText(str, size)
    if tw <= width and th <= height then return size, th end
  end
  local _, th = lcd.sizeText(str, SMLSIZE)
  return SMLSIZE, th
end

local function refresh(w)
  tick(w)
  local z = w.zone
  local white, grey = lcd.RGB(255, 255, 255), lcd.RGB(200, 205, 200)
  local colors = { ANGLE = lcd.RGB(20, 95, 50), HORIZON = lcd.RGB(20, 75, 130), ACRO = lcd.RGB(150, 75, 0) }
  lcd.setColor(CUSTOM_COLOR, colors[w.mode] or lcd.RGB(150, 25, 20))
  lcd.drawFilledRectangle(z.x, z.y, z.w, z.h, CUSTOM_COLOR)

  local beeper = on("ch8")
  local status = beeper and (w.arm .. "  BEEPER") or w.arm
  local _, small = lcd.sizeText(status, SMLSIZE)
  local tall = z.h >= 4 * small                         -- else there is room for the mode alone
  local edge = tall and small + 4 or 0
  local size, th = fit(w.mode, z.w - 8, z.h - 2 * edge)
  text(z.x + z.w // 2, z.y + (z.h - th) // 2, w.mode, size + CENTER, white)
  if tall then
    text(z.x + 6, z.y + 2, w.from, SMLSIZE, grey)
    text(z.x + z.w // 2, z.y + z.h - small - 4, status, SMLSIZE + CENTER, white)
  end
end

return { name = "FLTMODE", options = { { "Voice", BOOL, 1 } }, create = create, update = update, refresh = refresh, background = tick }
