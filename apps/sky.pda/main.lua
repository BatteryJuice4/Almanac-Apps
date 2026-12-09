-- Sky: the sun and the moon for a day where you are: sunrise and sunset, twilight, day
-- length and how it is changing, the moon's phase, its rise and set, and the next full and
-- new moons; a bar across the top shows the day's light hour by hour.
--
-- The place is the home city (Settings > Date & Time) or the GPS module's position
-- (Preferences). The arrows (or left and right) change the day; a tap on the date goes
-- back to today. Times are local; on a day the clocks change, they follow the offset at
-- the moment shown. astro.lua has the formulas.

local astro = require("astro")
local app = {}

local C_PREV, C_DATE, C_NEXT = 1, 2, 3
local M_TODAY, M_PREFS, M_ABOUT = 1, 2, 3
local SUN_H, CIVIL_H = -0.833, -6

local W, H = 240, 240
local day = 0          -- local day shown (days since 1970)
local place = nil      -- {lat, lon, name}
local info = {}        -- worked out for the day

local DAYS = {"Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"}
local MONTHS = {"January", "February", "March", "April", "May", "June", "July", "August",
                "September", "October", "November", "December"}

-- ---- Time ---------------------------------------------------------------------------------

local function offset()
  return pda.now() - os.time() -- local minus UTC, seconds
end

local function today()
  return pda.now() // 86400
end

local function clock(utc)
  if not utc then return "--" end
  local d = pda.date(utc + offset())
  local h = d.hour % 12
  if h == 0 then h = 12 end
  return string.format("%d:%02d %s", h, d.min, d.hour < 12 and "am" or "pm")
end

local function day_title(z)
  local d = pda.date(z * 86400)
  return string.format("%s, %s %d, %d", DAYS[d.wday], MONTHS[d.month], d.day, d.year)
end

local function short_date(utc)
  local d = pda.date(utc + offset())
  return string.format("%s %d", MONTHS[d.month]:sub(1, 3), d.day)
end

local function span(s)
  local m = (s + 30) // 60
  return string.format("%d h %d min", m // 60, m % 60)
end

-- ---- Working it out -------------------------------------------------------------------------

local function find_place()
  if pda.setting("place") == 2 and pda.API_REVISION >= 6 then
    local loc = pda.location()
    if loc and loc.fix then
      return {lat = loc.lat, lon = loc.lon, name = "Here (GPS)"}
    end
  end
  local h = pda.home()
  if h then
    local name = h.city
    if pda.setting("place") == 2 then name = name .. " (no GPS fix)" end
    return {lat = h.lat, lon = h.lon, name = name}
  end
  return nil
end

local function events(z)
  local t0 = z * 86400 - offset()
  local t1 = t0 + 86400
  local lat, lon = place.lat, place.lon
  local function sun(t) return astro.sun_altitude(t, lat, lon) end
  local function moon(t) return astro.moon_altitude(t, lat, lon) end
  local r = {t0 = t0}
  r.sun = astro.crossings(sun, SUN_H, t0, t1)
  r.civil = astro.crossings(sun, CIVIL_H, t0, t1)
  r.moon = astro.crossings(moon, SUN_H, t0, t1)
  -- daylight: the samples above the horizon (handles days with no sunrise or sunset)
  local up = 0
  for t = t0, t1 - 1, 300 do
    if sun(t + 150) >= SUN_H then up = up + 300 end
  end
  if r.sun.rise and r.sun.set and r.sun.set > r.sun.rise then
    up = r.sun.set - r.sun.rise
  end
  r.daylight = up
  -- solar noon: the highest the sun gets, to the minute
  local best, bt = -90, t0
  for t = t0, t1, 600 do
    local a = sun(t)
    if a > best then best, bt = a, t end
  end
  for t = bt - 600, bt + 600, 60 do
    local a = sun(t)
    if a > best then best, bt = a, t end
  end
  r.noon, r.noon_alt = bt, best
  -- the light through the day, for the bar: 0 night, 1 twilight, 2 day, every 10 minutes
  r.light = {}
  for i = 0, 143 do
    local a = sun(t0 + i * 600 + 300)
    r.light[i] = a >= SUN_H and 2 or a >= CIVIL_H and 1 or 0
  end
  local mid = t0 + 43200
  r.elong, r.lit, r.age = astro.moon_phase(mid)
  r.full = astro.next_phase(t0, 180)
  r.new = astro.next_phase(t0, 0)
  return r
end

local function work_out()
  place = find_place()
  if not place then return end
  info = events(day)
  local before = events(day - 1)
  info.change = info.daylight - before.daylight
end

local PHASES = {"New moon", "Waxing crescent", "First quarter", "Waxing gibbous", "Full moon",
                "Waning gibbous", "Last quarter", "Waning crescent"}

local function phase_name(e)
  return PHASES[math.floor(((e + 22.5) % 360) / 45) + 1]
end

-- ---- Drawing --------------------------------------------------------------------------------

local function draw_bar(x, y, w, h)
  for i = 0, 143 do
    local x0 = x + i * w // 144
    local x1 = x + (i + 1) * w // 144
    local l = info.light[i]
    if l == 0 then
      pda.fill_rect(x0, y, x1 - x0, h, pda.TEXT)
    elseif l == 1 then -- twilight: a half-tone
      for px = x0, x1 - 1 do
        for py = y + (px % 2), y + h - 1, 2 do
          pda.pixel(px, py, pda.TEXT)
        end
      end
    end
  end
  pda.rect(x, y, w, h, pda.TEXT)
  for hr = 6, 18, 6 do
    local tx = x + hr * w // 24
    pda.line(tx, y + h, tx, y + h + 2, pda.TEXT)
    local s = hr == 12 and "noon" or (hr < 12 and (hr .. " am") or ((hr - 12) .. " pm"))
    pda.text(tx - pda.text_width(s, "small") // 2, y + h + 3, s, "small")
  end
  if day == today() then -- now
    local n = (pda.now() % 86400) * w // 86400 + x
    pda.fill_rect(n - 1, y - 3, 3, 3, pda.ACCENT)
    pda.line(n, y, n, y + h - 1, pda.BG)
  end
end

local function draw_moon(cx, cy, r)
  local e = info.elong * math.pi / 180
  local south = place.lat < 0 -- seen from the south the moon is lit from the other side
  for dy = -r, r do
    local hw = math.sqrt(r * r - dy * dy)
    local a, b -- the lit part of this row, from a to b
    if info.elong <= 180 then
      a, b = hw * math.cos(e), hw
    else
      a, b = -hw, -hw * math.cos(e)
    end
    if south then a, b = -b, -a end
    local l, rr = math.floor(cx - hw + 0.5), math.floor(cx + hw + 0.5)
    local la, lb = math.floor(cx + a + 0.5), math.floor(cx + b + 0.5)
    -- dark, then light, then dark
    if la > l then pda.fill_rect(l, cy + dy, la - l, 1, pda.TEXT) end
    if rr > lb then pda.fill_rect(lb, cy + dy, rr - lb + 1, 1, pda.TEXT) end
  end
  for k = 0, 359, 2 do -- the outline (pda.circle fills)
    local a = k * math.pi / 180
    pda.pixel(math.floor(cx + r * math.cos(a) + 0.5), math.floor(cy + r * math.sin(a) + 0.5), pda.TEXT)
  end
end

-- for a day with no rising or setting: up or down all day
local function none_text(c)
  return c.up_all and "Up all day" or c.down_all and "Down all day" or "None"
end

local function pair(x, y, label, value)
  pda.text(x, y, label, "small")
  pda.text(x, y + 10, value, "bold")
end

function app.draw()
  pda.fill_rect(0, 36, W, H - 36, pda.BG)
  if not place then
    pda.text(12, 70, "Where are you?", "bold")
    pda.text(12, 90, "Choose a home city in Settings,")
    pda.text(12, 104, "Date & Time.")
    return
  end
  local name = string.format("%s  %.2f, %.2f", place.name, place.lat, place.lon)
  pda.text((W - pda.text_width(name, "small")) // 2, 37, name, "small")
  draw_bar(8, 52, W - 16, 12)

  local y = 82
  local x2 = W // 2 + 4
  pda.text(4, y, "Sun", "bold")
  pda.line(30, y + 6, W - 5, y + 6, pda.FRAME)
  y = y + 14
  local s = info.sun
  pair(8, y, "Sunrise", s.rise and clock(s.rise) or none_text(s))
  pair(x2, y, "Sunset", s.set and clock(s.set) or none_text(s))
  y = y + 24
  local ch = info.change
  local ac, sign = math.abs(ch), ch > 0 and "+" or "-"
  local chs = ac < 5 and "same as yesterday" or
              ac < 60 and string.format("%s%d s", sign, ac) or
              string.format("%s%d min %d s", sign, ac // 60, ac % 60)
  pair(8, y, "Daylight", span(info.daylight))
  pda.text(x2, y, "Change", "small")
  pda.text(x2, y + 10, chs, "std")
  y = y + 24
  pair(8, y, "Dawn", clock(info.civil.rise))
  pair(x2, y, "Dusk", clock(info.civil.set))

  y = y + 26
  pda.text(4, y, "Moon", "bold")
  pda.line(36, y + 6, W - 5, y + 6, pda.FRAME)
  y = y + 14
  draw_moon(26, y + 20, 18)
  local tx = 52
  pda.text(tx, y, phase_name(info.elong), "bold")
  pda.text(tx, y + 12, string.format("%d%% lit, %d days old", math.floor(info.lit * 100 + 0.5),
                                     math.floor(info.age)), "small")
  local m = info.moon
  local rs
  if m.up_all or m.down_all then
    rs = none_text(m)
  else
    rs = (m.rise and ("Rises " .. clock(m.rise)) or "No rise") .. "   " ..
         (m.set and ("Sets " .. clock(m.set)) or "No set")
  end
  pda.text(tx, y + 24, rs, "small")
  local nx = {}
  if info.full then nx[#nx + 1] = "Full " .. short_date(info.full) end
  if info.new then nx[#nx + 1] = "New " .. short_date(info.new) end
  pda.text(tx, y + 36, table.concat(nx, "   "), "small")
end

-- ---- Screens and events -----------------------------------------------------------------------

local function show(z)
  day = z
  work_out()
  pda.set(C_DATE, day_title(z))
  pda.draw_controls()
  app.draw()
end

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.title("Sky")
  pda.menu{
    {"Options", {M_TODAY, "Go to Today", "T"}, {M_PREFS, "Preferences...", "P"},
     {M_ABOUT, "About Sky"}},
  }
  if pda.API_REVISION < 20 then
    pda.label{id = C_DATE, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Sky needs a newer system (pda.h revision 20)."}
    return
  end
  pda.repeatbutton{id = C_PREV, x = 4, y = 21, w = 14, h = 14, style = "left"}
  pda.button{id = C_DATE, x = 22, y = 20, w = W - 44, text = "", frame = false}
  pda.repeatbutton{id = C_NEXT, x = W - 18, y = 21, w = 14, h = 14, style = "right"}
  show(today())
end

function app.control(id)
  if id == C_PREV then show(day - 1)
  elseif id == C_NEXT then show(day + 1)
  elseif id == C_DATE then show(today()) end -- a tap on the date: back to today
end

function app.key(name)
  if name == "left" or name == "up" then show(day - 1)
  elseif name == "right" or name == "down" then show(day + 1) end
end

function app.menu(id)
  if id == M_TODAY then
    show(today())
  elseif id == M_PREFS then
    pda.settings_page()
    show(day)
  elseif id == M_ABOUT then
    pda.alert("About Sky", "Sun and moon times from the Astronomical Almanac's formulas: " ..
              "within a minute or two for the sun, a few minutes for the moon. Version 1.0.")
  end
end

return app
