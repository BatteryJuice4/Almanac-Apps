-- Power Log: the battery and how the device spends it, from the system's power history
-- (pda.power_history, pda.h revision 20): the charge now and a guess at how long it lasts,
-- a chart of the last day or week, how long the device was on, how often it woke (by
-- you, by alarms, or by itself for mail and weather) and when it was charged; and the
-- events themselves, newest first.
--
-- The system notes a reading every 30 minutes while the device is on and at each turn on
-- and off, so the chart has steps where it slept. Nothing here is written anywhere.

local app = {}

local ID_DAY, ID_WEEK, ID_EVENTS = 1, 2, 3
local ID_CHART, ID_LIST = 10, 11
local M_REFRESH, M_PREFS, M_ABOUT = 1, 2, 3
local HOUR, DAY = 3600, 86400

local W, H = 240, 240
local view = "day"     -- "day", "week" or "events"
local hist = {}        -- pda.power_history(), oldest first
local stats = {}       -- for the chart views
local made = {}        -- controls made for the current view

-- ---- Text --------------------------------------------------------------------------

local DAYS = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"}

local function clock(t)
  local d = pda.date(t)
  local h = d.hour % 12
  if h == 0 then h = 12 end
  return string.format("%d:%02d %s", h, d.min, d.hour < 12 and "am" or "pm")
end

local function span(secs)
  local m = secs // 60
  if m < 60 then
    return string.format("%d min", m)
  elseif m < 48 * 60 then
    return string.format("%d h %d min", m // 60, m % 60)
  end
  return string.format("%d days %d h", m // (24 * 60), m // 60 % 24)
end

-- "once", "3 times", with what follows if anything
local function times(n, what)
  local s = n == 1 and "once" or string.format("%d times", n)
  return what ~= "" and (s .. " " .. what) or s
end

local KIND = {start = "Started", on = "Turned on", alarm = "Woke for an alarm",
              background = "Woke for mail/weather", off = "Turned off",
              plug = "Plugged in", unplug = "Unplugged", sample = "Reading"}

-- ---- Working it out ----------------------------------------------------------------

-- The charge at time t: the last reading at or before it (nil before the first).
local function charge_at(t)
  local p = nil
  for _, e in ipairs(hist) do
    if e.time > t then break end
    if e.percent then p = e.percent end
  end
  return p
end

local ON = {start = true, on = true, alarm = true}
local OFF = {off = true, background = true}

local function work_out(len, buckets)
  local now = pda.now()
  local from = now - len
  local s = {on = 0, turned_on = 0, alarms = 0, background = 0, charged = 0}
  -- on time: the state at `from` is the last event's before it
  local on, since = false, from
  for _, e in ipairs(hist) do
    if e.time <= from then
      if ON[e.kind] then on = true elseif OFF[e.kind] then on = false end
    elseif e.time <= now then
      if ON[e.kind] and not on then on, since = true, e.time end
      if OFF[e.kind] and on then s.on = s.on + (e.time - since); on = false end
      if e.kind == "on" then s.turned_on = s.turned_on + 1 end
      if e.kind == "alarm" then s.alarms = s.alarms + 1 end
      if e.kind == "background" then s.background = s.background + 1 end
      if e.kind == "plug" then s.charged = s.charged + 1 end
    end
  end
  if on then s.on = s.on + (now - since) end
  s.on = math.min(s.on, len)
  s.off = len - s.on
  -- the drain off the charger: the drops between readings while unplugged
  local plugged, last, used, hours = false, nil, 0, 0
  for _, e in ipairs(hist) do
    if e.kind == "plug" then plugged = true; last = nil
    elseif e.kind == "unplug" then plugged = false; last = nil end
    if e.time > from and e.time <= now and e.percent and not plugged then
      if last and e.percent <= last.percent then
        used = used + (last.percent - e.percent)
        hours = hours + (e.time - last.time) / HOUR
      end
      last = e
    elseif e.percent and not plugged then
      last = e
    end
  end
  s.used, s.hours = used, hours
  -- the chart: the charge at the end of each step; steps before the first reading take
  -- the first one's
  local values, first = {}, nil
  for i = 1, buckets do
    local p = charge_at(from + len * i // buckets)
    values[i] = p or false
    first = first or p
  end
  for i = 1, buckets do
    if not values[i] then values[i] = first or 0 end
  end
  s.values = first and values or nil
  return s
end

local function estimate(pct)
  local s = work_out(7 * DAY, 2) -- the week's rate is steadier than the day's
  if not pct or s.hours < 2 or s.used < 1 then
    return "Not enough readings for an estimate yet"
  end
  local left = pct / (s.used / s.hours)
  if left >= 48 then
    return string.format("About %d days left", math.floor(left / 24 + 0.5))
  end
  return string.format("About %d hours left", math.floor(left + 0.5))
end

-- ---- Screens -----------------------------------------------------------------------

local function drop()
  for id in pairs(made) do
    pda.remove(id)
  end
  made = {}
end

local function event_rows()
  local rows, readings = {}, pda.setting("readings")
  for i = #hist, 1, -1 do
    local e = hist[i]
    if readings or e.kind ~= "sample" then
      local d = pda.date(e.time)
      rows[#rows + 1] = string.format("%s%s\t%s %s", KIND[e.kind] or e.kind,
                                      e.percent and string.format(", %d%%", e.percent) or "",
                                      DAYS[d.wday], clock(e.time))
    end
  end
  if #rows == 0 then rows[1] = "Nothing yet" end
  return rows
end

local function build()
  drop()
  if view == "events" then
    pda.list{id = ID_LIST, x = 0, y = 70, w = W, h = H - 70, items = event_rows(),
             font = "small", style = "columns"}
    made[ID_LIST] = true
    return
  end
  local len = view == "day" and DAY or 7 * DAY
  stats = work_out(len, view == "day" and 48 or 56)
  if stats.values then
    pda.chart{id = ID_CHART, x = 6, y = 72, w = W - 12, h = 70, values = stats.values,
              min = 0, max = 100, style = "line"}
    made[ID_CHART] = true
  end
end

function app.draw()
  pda.fill_rect(0, 18, W, 34, pda.BG)
  local pct = pda.battery()
  local x = pda.text(4, 21, pct and string.format("%d%%", pct) or "--", "large")
  local src = pda.power_source()
  local state = src.charging and ("Charging" .. (src.pad and " on the pad" or " (USB)"))
                or src.full and "Charged" or src.fault and "Not charging"
                or (src.usb or src.pad) and "On outside power" or "On battery"
  pda.text(x + 10, 21, state, "bold")
  pda.text(x + 10, 34, (src.usb or src.pad) and "" or estimate(pct), "small")
  if view == "events" then return end
  local top = 146
  pda.fill_rect(0, top, W, H - top, pda.BG)
  if not stats.values then
    pda.text(10, 100, "No readings yet", "std", pda.FRAME)
  else
    pda.text(6, top, view == "day" and "24 hours ago" or "7 days ago", "small")
    pda.text(W - 6 - pda.text_width("now", "small"), top, "now", "small")
  end
  local y = top + 16
  local function line(s)
    pda.text(6, y, s)
    y = y + pda.font_height("std") + 2
  end
  line(string.format("On %s, off %s", span(stats.on), span(stats.off)))
  line("Turned on " .. times(stats.turned_on, "") ..
       (stats.alarms > 0 and (", " .. times(stats.alarms, "by alarms")) or ""))
  line("Woke " .. times(stats.background, "for mail and weather"))
  line(stats.charged == 0 and "Not charged" or ("Charged " .. times(stats.charged, "")))
end

local function show()
  build()
  pda.draw_controls() -- the form again: controls came and went
  app.draw()
end

local function read()
  hist = pda.power_history(1024)
end

-- ---- App -------------------------------------------------------------------------------

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.title("Power Log")
  pda.menu{
    {"Options", {M_REFRESH, "Refresh", "R"}, {M_PREFS, "Preferences...", "P"},
     {M_ABOUT, "About Power Log"}},
  }
  if pda.API_REVISION < 20 then
    pda.label{id = 20, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Power Log needs a newer system (pda.h revision 20)."}
    return
  end
  local bw = 56
  local x0 = (W - 3 * bw + 2) // 2
  pda.push{id = ID_DAY, x = x0, y = 52, w = bw, text = "Day", group = 1, on = true,
           style = "segment"}
  pda.push{id = ID_WEEK, x = x0 + bw - 1, y = 52, w = bw, text = "Week", group = 1,
           style = "segment"}
  pda.push{id = ID_EVENTS, x = x0 + 2 * bw - 2, y = 52, w = bw, text = "Events", group = 1,
           style = "segment"}
  read()
  build()
end

function app.control(id, value)
  if id == ID_DAY or id == ID_WEEK or id == ID_EVENTS then
    view = id == ID_DAY and "day" or id == ID_WEEK and "week" or "events"
    show()
  end
end

function app.menu(id)
  if id == M_REFRESH then
    read()
    show()
  elseif id == M_PREFS then
    pda.settings_page()
    show()
  elseif id == M_ABOUT then
    pda.alert("About Power Log", "The battery and how the device spends it, from the " ..
              "system's power history. Version 1.0.")
  end
end

return app
