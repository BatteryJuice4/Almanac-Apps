-- Sky: the sun and the moon for a day where you are: sunrise and sunset, twilight, day
-- length and how it is changing, the moon's phase, its rise and set, and the next full and
-- new moons; a bar across the top shows the day's light hour by hour.
--
-- The place is the home city (Settings > Time Zone) or the GPS module's position
-- (Preferences). The arrows (or left and right) change the day; a tap on the date goes
-- back to today. Times are local; on a day the clocks change, they follow the offset at
-- the moment shown. astro.lua has the formulas.
--
-- View > Star Chart shows the sky overhead at an hour (tonight's first dark hour when it
-- opens by day): the horizon is the circle, north at the top and east at the left, as when
-- you lie on your back with your head to the north. Stars to magnitude 4.5 (stars.lua, made
-- by tools/mkstars.py), the five bright planets, the moon, our own figures for the
-- constellations (Preferences); the arrows move an hour, up and down a day; a tap names
-- what is under the pen and says where to look.

local astro = require("astro")
local stars = require("stars")
local app = {}

local C_PREV, C_DATE, C_NEXT = 1, 2, 3
local M_TODAY, M_PREFS, M_ABOUT, M_SUN, M_CHART = 1, 2, 3, 4, 5
local SUN_H, CIVIL_H = -0.833, -6

local W, H = 240, 240
local day = 0          -- local day shown (days since 1970)
local place = nil      -- {lat, lon, name}
local info = {}        -- worked out for the day
local view = "sun"     -- or "chart"
local chart_t = 0      -- the chart's moment, UTC seconds
local keyed = false    -- worked with keys: the stars are places for their frame
local marks = {}       -- what the chart drew: {x, y, what}, for taps
local draw_chart       -- below, with the chart's other functions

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
  return pda.format("time", utc + offset())
end

local function day_title(z)
  local d = pda.date(z * 86400)
  if pda.time_style().order == "mdy" then
    return string.format("%s, %s %d, %d", DAYS[d.wday], MONTHS[d.month], d.day, d.year)
  end
  return string.format("%s, %d %s %d", DAYS[d.wday], d.day, MONTHS[d.month], d.year)
end

local function short_date(utc)
  return pda.format("day", utc + offset())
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
    local s = hr == 12 and "noon" or pda.format("hour", hr * 3600)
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
  if place and view == "chart" then
    draw_chart()
    return
  end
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

-- ---- The star chart ---------------------------------------------------------------------------

local WINDS = {"N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W",
               "WNW", "NW", "NNW"}

local function wind(az) return WINDS[math.floor((az + 11.25) % 360 / 22.5) + 1] end

local function chart_geometry()
  local top = 38
  local R = math.min(W // 2 - 6, (H - top) // 2 - 3)
  return W // 2, top + (H - top) // 2, R
end

-- where (alt, az) lands on the chart: a stereographic map of the sky above the horizon
local function project(alt, az, cx, cy, R)
  local r = R * math.tan((90 - alt) * math.pi / 360)
  local a = az * math.pi / 180
  return math.floor(cx - r * math.sin(a) + 0.5), math.floor(cy - r * math.cos(a) + 0.5)
end

local function dotted(x0, y0, x1, y1, color)
  local n = math.max(math.abs(x1 - x0), math.abs(y1 - y0))
  for k = 0, n, 2 do
    pda.pixel(x0 + (x1 - x0) * k // math.max(n, 1), y0 + (y1 - y0) * k // math.max(n, 1), color)
  end
end

local function star_dot(x, y, mag, color)
  if mag <= 0.5 then
    pda.circle(x, y, 2, color)
  elseif mag <= 1.5 then
    pda.fill_rect(x - 1, y, 3, 1, color)
    pda.fill_rect(x, y - 1, 1, 3, color)
  elseif mag <= 2.5 then
    pda.fill_rect(x, y, 2, 2, color)
  else
    pda.pixel(x, y, color)
  end
end

-- Labels: each tries beside its object, then the other side, above and below, inside the
-- circle and clear of those placed already; one that fits nowhere is left out.
local placed = {}

local function label(x, y, text, cx, cy, R, color, gap)
  local tw, th = pda.text_width(text, "small"), 9
  gap = gap or 4
  local tries = {{x + gap, y - 4}, {x - gap - tw, y - 4}, {x - tw // 2, y - gap - th},
                 {x - tw // 2, y + gap}}
  for _, p in ipairs(tries) do
    local lx, ly = p[1], p[2]
    local inside = true
    for _, c in ipairs({{lx, ly}, {lx + tw, ly}, {lx, ly + th}, {lx + tw, ly + th}}) do
      if (c[1] - cx) ^ 2 + (c[2] - cy) ^ 2 > (R - 2) ^ 2 then inside = false break end
    end
    local clear = inside
    for _, q in ipairs(placed) do
      if not clear then break end
      if lx < q[1] + q[3] and q[1] < lx + tw and ly < q[2] + q[4] and q[2] < ly + th then clear = false end
    end
    if clear then
      placed[#placed + 1] = {lx - 1, ly, tw + 2, th}
      pda.text(lx, ly, text, "small", color)
      return
    end
  end
end

local function chart_title()
  return short_date(chart_t) .. "  " .. clock(chart_t)
end

function draw_chart()
  local cx, cy, R = chart_geometry()
  local lat, lon, t = place.lat, place.lon, chart_t
  local sky, ink = pda.TEXT, pda.BG -- a dark sky, light stars, in every theme
  marks = {}
  placed = {{cx - 4, cy - R + 2, 9, 9}, {cx - 4, cy + R - 12, 9, 9}, -- the compass points
            {cx - R + 2, cy - 5, 9, 9}, {cx + R - 10, cy - 5, 9, 9}}
  pda.circle(cx, cy, R, sky)
  local S = stars.STARS
  local pos = {}
  for i = 1, #S // 3 do
    local alt, az = astro.horizontal(t, S[i * 3 - 2] / 10, S[i * 3 - 1] / 10, lat, lon)
    if alt > 0 then
      local x, y = project(alt, az, cx, cy, R)
      pos[i] = {x, y, alt, az}
    end
  end
  if pda.setting("figures") ~= 2 then
    for _, f in ipairs(stars.FIGURES) do
      for k = 1, #f, 2 do
        local a, b = pos[f[k]], pos[f[k + 1]]
        if a and b then dotted(a[1], a[2], b[1], b[2], ink) end
      end
    end
  end
  for i = #S // 3, 1, -1 do -- faint first, so the bright ones are on top
    local p = pos[i]
    if p then
      local mag = S[i * 3] / 10
      star_dot(p[1], p[2], mag, ink)
      marks[#marks + 1] = {p[1], p[2], i = i, mag = mag, alt = p[3], az = p[4]}
    end
  end
  -- the moon, the planets and the sun on top
  local bodies = {}
  for i, name in ipairs(astro.PLANET_NAMES) do
    local ra, dec = astro.planet(t, i)
    bodies[#bodies + 1] = {name, ra, dec, 2}
  end
  local mra, mdec = astro.moon_equatorial(t)
  bodies[#bodies + 1] = {"Moon", mra, mdec, 4}
  local sra, sdec = astro.sun_equatorial(t)
  bodies[#bodies + 1] = {"Sun", sra, sdec, 5}
  for _, b in ipairs(bodies) do
    local alt, az = astro.horizontal(t, b[2], b[3], lat, lon)
    if alt > 0 then
      local x, y = project(alt, az, cx, cy, R)
      pda.circle(x, y, b[4] + 1, ink)
      pda.circle(x, y, b[4] - 1, sky)
      if b[1] == "Moon" then pda.circle(x, y, b[4] - 1, ink) end
      marks[#marks + 1] = {x, y, body = b[1], alt = alt, az = az, size = b[4]}
    end
  end
  for _, m in ipairs(marks) do
    if m.body then label(m[1], m[2], m.body, cx, cy, R, ink, m.size + 3) end
  end
  if pda.setting("figures") == 2 then -- without figures, the bright stars' names
    for i = 1, #S // 3 do
      local p, name = pos[i], stars.NAMES[i]
      if p and name and S[i * 3] <= 15 and p[3] > 5 then label(p[1], p[2], name, cx, cy, R, ink) end
    end
  else
    for _, f in ipairs(stars.FIGURES) do
      local p = f.label and pos[f.label]
      if p and f.name ~= "" and p[3] > 5 then label(p[1], p[2], f.name, cx, cy, R, ink) end
    end
  end
  -- the points of the compass, just inside the horizon
  local function point(text, x, y) pda.text(x - pda.text_width(text, "small") // 2, y - 4, text, "small", ink) end
  point("N", cx, cy - R + 7)
  point("S", cx, cy + R - 7)
  point("E", cx - R + 6, cy)
  point("W", cx + R - 6, cy)
  if pda.key_spots then -- worked with keys: the planets, then the brightest stars
    local s = {}
    for k = #marks, 1, -1 do
      local m = marks[k]
      if #s < 64 and (m.body or m.mag <= 2) then s[#s + 1] = {m[1] - 4, m[2] - 4, 9, 9} end
    end
    keyed = pda.key_spots(s)
  end
  if astro.sun_altitude(t, lat, lon) > -0.833 then
    pda.text(2, H - 12, "Daytime", "small")
  end
end

-- the first dark hour of the evening when the sun is up now, else now
local function chart_start()
  local now = pda.now() - offset()
  if astro.sun_altitude(now, place.lat, place.lon) < -6 then return now end
  local z = today()
  local t0 = z * 86400 - offset()
  local c = astro.crossings(function(t) return astro.sun_altitude(t, place.lat, place.lon) end,
                            -12, t0, t0 + 86400)
  if c.set and c.set > now then
    local loc = c.set + offset()
    return (loc // 3600 + 1) * 3600 - offset()
  end
  return now
end

local function tap_chart(x, y)
  local best, bd = nil, 100
  for _, m in ipairs(marks) do
    local d = (m[1] - x) ^ 2 + (m[2] - y) ^ 2
    if m.body then d = d - 30 end -- the planets win a near tie
    if d < bd then best, bd = m, d end
  end
  if not best then return end
  local where = string.format("%d° up in the %s", math.floor(best.alt + 0.5), wind(best.az))
  if best.body then
    pda.status(best.body .. ": " .. where)
  else
    local name = stars.NAMES[best.i]
    pda.status(name and (name .. ": " .. where) or
               string.format("Magnitude %.1f star: %s", best.mag, where))
  end
end

-- ---- Screens and events -----------------------------------------------------------------------

local function show(z)
  day = z
  if pda.key_spots then pda.key_spots{} end
  work_out()
  pda.set(C_DATE, day_title(z))
  pda.draw_controls()
  app.draw()
end

local function show_chart(t)
  if not place then place = find_place() end
  if not place then view = "sun" show(day) return end
  view = "chart"
  chart_t = t or chart_start()
  pda.set(C_DATE, chart_title())
  pda.draw_controls()
  app.draw()
end

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.title("Sky")
  pda.menu{
    {"View", {M_SUN, "Sun and Moon", "S"}, {M_CHART, "Star Chart", "C"}},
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
  if view == "chart" then
    if id == C_PREV then show_chart(chart_t - 3600)
    elseif id == C_NEXT then show_chart(chart_t + 3600)
    elseif id == C_DATE then show_chart(pda.now() - offset()) end -- back to now
    return
  end
  if id == C_PREV then show(day - 1)
  elseif id == C_NEXT then show(day + 1)
  elseif id == C_DATE then show(today()) end -- a tap on the date: back to today
end

function app.key(name)
  if view == "chart" then
    if keyed then -- the arrows go from star to star, and up from the highest to the time
      if name == "up" and pda.key_spot() then pda.focus(C_NEXT) end
      return
    end
    local step = (name == "left" and -3600) or (name == "right" and 3600) or
                 (name == "up" and -86400) or (name == "down" and 86400)
    if step then show_chart(chart_t + step) end
    return
  end
  if name == "left" or name == "up" then show(day - 1)
  elseif name == "right" or name == "down" then show(day + 1) end
end

function app.pen_down(x, y)
  if view == "chart" and y > 36 then tap_chart(x, y) end
end

function app.menu(id)
  if id == M_SUN then
    view = "sun"
    show(day)
  elseif id == M_CHART then
    show_chart()
  elseif id == M_TODAY then
    if view == "chart" then show_chart() else show(today()) end
  elseif id == M_PREFS then
    pda.settings_page()
    if view == "chart" then show_chart(chart_t) else show(day) end
  elseif id == M_ABOUT then
    pda.alert("About Sky", "Sun and moon times from the Astronomical Almanac's formulas: " ..
              "within a minute or two for the sun, a few minutes for the moon. Stars from the Yale " ..
              "Bright Star Catalogue; planets from Paul Schlyter's formulas. Version 1.1.")
  end
end

return app
