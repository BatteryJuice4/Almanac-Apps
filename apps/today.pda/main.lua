-- Today: the day at a glance. The weather from Weather's last forecast, the day's events
-- from Date Book, the to-dos that are due, unread messages and the battery, all read
-- through the system's read-only summaries (pda.h revision 20). Nothing is changed.
--
-- The data is read when the app opens, from Options > Refresh, and again at midnight;
-- reading it more often would wake the card for nothing. Up and down page through a long
-- day; so does the scroll bar.

local app = {}

local M_REFRESH, M_PREFS, M_ABOUT = 1, 2, 3
local ID_SCROLL = 1
local DAY = 86400

local W, H = 240, 240
local rows = {}  -- what is shown, a line each: {kind = ..., ...}
local top = 1    -- the first row on the screen
local body = "std"
local footer = nil

-- ---- Text helpers ------------------------------------------------------------------

local DAYS = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"}

local function midnight(t)
  return t - t % DAY
end

-- 2:30 pm or 14:30, as the user writes times
local function clock(t)
  return pda.format("time", t)
end

local function date_text(t)
  return DAYS[pda.date(t).wday] .. " " .. pda.format("day", t)
end

-- s cut with "..." to fit w pixels
local function fit(s, font, w)
  if pda.text_width(s, font) <= w then
    return s
  end
  local n = utf8.len(s) or #s
  while n > 0 do
    local cut = s:sub(1, (utf8.offset(s, n + 1) or (#s + 1)) - 1) .. "..."
    if pda.text_width(cut, font) <= w then
      return cut
    end
    n = n - 1
  end
  return "..."
end

-- a whole number of degrees in the user's unit (the fonts have no degree sign: one is
-- drawn after the number)
local function degrees(c, f)
  if c == nil then return "--" end
  local v = f and (c * 9 / 5 + 32) or c
  return string.format("%d", math.floor(v + 0.5))
end

local COND = {clear = "Clear", partly = "Partly cloudy", cloudy = "Cloudy", fog = "Fog",
              drizzle = "Drizzle", rain = "Rain", heavy_rain = "Heavy rain",
              showers = "Showers", sleet = "Sleet", snow = "Snow", thunder = "Thunder",
              wind = "Windy", unknown = ""}

-- ---- Reading -----------------------------------------------------------------------

local function add(r)
  rows[#rows + 1] = r
end

local function weather_rows()
  local f = pda.forecast()
  if not f then
    return
  end
  add{kind = "head", text = "Weather", right = f.place}
  local now = f.text ~= "" and f.text or COND[f.cond] or ""
  add{kind = "weather", temp = degrees(f.temp, f.fahrenheit), text = now}
  local d = f.days[1]
  if d then
    local s = string.format("High %s  Low %s", degrees(d.hi, f.fahrenheit),
                            degrees(d.lo, f.fahrenheit))
    if d.pop and d.pop > 0 then
      s = s .. string.format("   Rain %d%%", d.pop)
    end
    add{kind = "text", text = s, small = true}
  end
  if f.alerts > 0 then
    add{kind = "alert", text = f.alert .. (f.alerts > 1 and string.format(" (+%d)", f.alerts - 1) or "")}
  end
  if pda.now() - f.fetched > 6 * 3600 then
    add{kind = "text", text = "From " .. date_text(f.fetched) .. ", " .. clock(f.fetched),
        small = true}
  end
end

local function agenda_rows(days)
  local today = midnight(pda.now())
  local events = pda.agenda(days)
  local by_day = {}
  for _, e in ipairs(events) do
    local k = (midnight(e.start) - today) // DAY + 1
    by_day[k] = by_day[k] or {}
    table.insert(by_day[k], e)
  end
  for k = 1, days do
    local head = k == 1 and "Today" or k == 2 and "Tomorrow" or date_text(today + (k - 1) * DAY)
    add{kind = "head", text = head}
    local list = by_day[k] or {}
    if #list == 0 then
      add{kind = "note", text = k == 1 and "Nothing planned" or "Nothing yet"}
    end
    for _, e in ipairs(list) do
      add{kind = "event", time = e.all_day and "All day" or clock(e.start), text = e.title,
          alarm = e.alarm}
    end
  end
end

local function todo_rows(undated)
  local today = midnight(pda.now())
  add{kind = "head", text = "To Do"}
  local list = pda.todos(pda.now(), undated)
  if #list == 0 then
    add{kind = "note", text = "Nothing due"}
  end
  for _, t in ipairs(list) do
    local when = ""
    if t.due and t.due < today then
      when = "late"
    elseif t.due then
      when = "today"
    end
    add{kind = "todo", prio = t.priority, text = t.text, when = when}
  end
end

-- Other apps' glance cards (pda.h revision 51), only when the user has turned them on in
-- Settings: pda.glances() answers nil, "off" otherwise (and older systems have no such call).
local function glance_rows()
  local cards = pda.glances and pda.glances()
  if not cards or #cards == 0 then
    return
  end
  add{kind = "head", text = "From Your Apps"}
  for _, c in ipairs(cards) do
    local first, second = c.text:match("^([^\n]*)\n?(.*)$")
    add{kind = "glance", name = c.name, text = first}
    if second ~= "" then
      add{kind = "text", text = second, small = true, indent = 14}
    end
  end
end

local function footer_text()
  local u = pda.unread()
  local parts = {}
  if u.mail > 0 then parts[#parts + 1] = string.format("Mail %d", u.mail) end
  if u.texts > 0 then parts[#parts + 1] = string.format("Texts %d", u.texts) end
  if u.mesh > 0 then parts[#parts + 1] = string.format("Mesh %d", u.mesh) end
  if u.notifications > 0 then parts[#parts + 1] = string.format("Notices %d", u.notifications) end
  local left = #parts > 0 and table.concat(parts, "  ") or "No new messages"
  local b = pda.battery()
  local p = pda.power_source()
  local right = b and string.format("%d%%", b) or ""
  if p.charging then
    right = "Charging " .. right
  elseif p.full then
    right = "Charged"
  end
  return left, right
end

local function read()
  rows = {}
  body = pda.body_font()
  if pda.setting("weather") then
    weather_rows()
  end
  agenda_rows(pda.setting("days"))
  todo_rows(pda.setting("undated"))
  glance_rows()
  if pda.setting("footer") then
    local l, r = footer_text()
    footer = {left = l, right = r}
  else
    footer = nil
  end
end

-- ---- Layout and drawing --------------------------------------------------------------

local function row_h()
  return pda.font_height(body) + 3
end

local function body_bottom()
  return footer and (H - pda.font_height("small") - 6) or H
end

local function visible()
  return math.max(1, (body_bottom() - 20) // row_h())
end

local scroll_made = false

local function drop_scroll()
  if scroll_made then
    pda.remove(ID_SCROLL)
    scroll_made = false
  end
end

local function place_scroll()
  local n, page = #rows, visible()
  local needed = n > page
  if needed then
    top = math.max(1, math.min(top, n - page + 1))
    drop_scroll() -- made again with the new range
    scroll_made = true
    pda.scrollbar{id = ID_SCROLL, x = W - 7, y = 20, h = page * row_h(), min = 0,
                  max = n - page, page = page, value = top - 1}
  else
    top = 1
    drop_scroll()
  end
  return needed
end

-- a small bell, 7 x 7, for events with an alarm
local BELL = "\x10\x38\x38\x38\x7C\x00\x10"

local function draw_row(r, y, w)
  local h = row_h()
  local fh = pda.font_height(body)
  local ty = y + (h - fh) // 2
  if r.kind == "head" then
    local x = pda.text(2, ty, r.text, "bold")
    local rx = w - 2
    if r.right then
      local s = fit(r.right, "small", w - x - 12)
      rx = w - 2 - pda.text_width(s, "small")
      pda.text(rx, y + (h - pda.font_height("small")) // 2, s, "small")
      rx = rx - 4
    end
    local my = y + h // 2
    if rx > x + 4 then
      pda.line(x + 4, my, rx, my, pda.FRAME)
    end
  elseif r.kind == "event" then
    local tw = pda.text_width("12:00 pm", "small") + 4
    pda.text(6 + tw - pda.text_width(r.time, "small"), y + (h - pda.font_height("small")) // 2,
             r.time, "small")
    local x = 6 + tw + 6
    local room = w - x - (r.alarm and 12 or 2)
    pda.text(x, ty, fit(r.text, body, room), body)
    if r.alarm then
      pda.bitmap(w - 9, y + (h - 7) // 2, 7, 7, BELL)
    end
  elseif r.kind == "todo" then
    -- the priority in a small box, the text, and "late" or "today" at the right
    local bx = 6
    pda.rect(bx, y + (h - 9) // 2, 9, 9, pda.FRAME)
    pda.text(bx + 2, y + (h - 9) // 2 + 1, tostring(r.prio), "small")
    local wt = r.when ~= "" and pda.text_width(r.when, "small") + 6 or 0
    pda.text(bx + 14, ty, fit(r.text, body, w - bx - 16 - wt), body)
    if r.when ~= "" then
      pda.text(w - 2 - pda.text_width(r.when, "small"), y + (h - pda.font_height("small")) // 2,
               r.when, "small")
    end
  elseif r.kind == "weather" then
    local x = pda.text(6, ty, r.temp, "bold")
    pda.rect(x + 1, ty + 1, 3, 3, pda.TEXT) -- the degree sign
    pda.text(x + 8, ty, fit(r.text, body, w - x - 10), body)
  elseif r.kind == "alert" then
    pda.fill_rect(4, y + 1, w - 8, h - 2, pda.TEXT)
    pda.text(8, ty, fit("! " .. r.text, "bold", w - 16), "bold", pda.BG)
  elseif r.kind == "glance" then
    local x = pda.text(6, ty, fit(r.name, "bold", w // 2), "bold")
    pda.text(x + 6, ty, fit(r.text, body, w - x - 8), body)
  elseif r.kind == "note" then
    pda.text(10, ty, r.text, body, pda.FRAME)
  else
    local f = r.small and "small" or body
    local x = r.indent or 6
    pda.text(x, y + (h - pda.font_height(f)) // 2, fit(r.text, f, w - x - 2), f)
  end
end

function app.draw()
  local scroll = #rows > visible()
  local w = scroll and (W - 9) or W
  pda.fill_rect(0, 18, w, body_bottom() - 18, pda.BG)
  local y = 20
  for i = top, math.min(#rows, top + visible() - 1) do
    draw_row(rows[i], y, w)
    y = y + row_h()
  end
  if footer then
    local fy = body_bottom() + 2
    pda.fill_rect(0, fy - 2, W, H - fy + 2, pda.BG)
    pda.line(0, fy, W - 1, fy, pda.FRAME)
    local r = footer.right
    local rw = pda.text_width(r, "small")
    pda.text(2, fy + 3, fit(footer.left, "small", W - rw - 10), "small")
    pda.text(W - 2 - rw, fy + 3, r, "small")
  end
  -- the date in the title bar's free part
  local d = date_text(pda.now())
  pda.text(W - 2 - pda.text_width(d, "bold"), 3, d, "bold")
end

local function show()
  place_scroll()
  app.draw()
end

-- ---- App -------------------------------------------------------------------------------

local function until_midnight()
  local now = pda.now()
  return (midnight(now) + DAY - now + 1) * 1000
end

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.title("Today")
  pda.menu{
    {"Options", {M_REFRESH, "Refresh", "R"}, {M_PREFS, "Preferences...", "P"},
     {M_ABOUT, "About Today"}},
  }
  if pda.API_REVISION < 20 then
    pda.label{id = 2, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Today needs a newer system (pda.h revision 20)."}
    return
  end
  read()
  place_scroll()
  pda.timer(until_midnight())
end

function app.timer()
  read() -- a new day
  show()
  pda.timer(until_midnight())
end

function app.menu(id)
  if id == M_REFRESH then
    read()
    show()
  elseif id == M_PREFS then
    if pda.settings_page() then
      read()
    end
    show()
  elseif id == M_ABOUT then
    pda.alert("About Today", "The day at a glance: weather, events, to-dos and messages, " ..
              "read from the other apps. Version 1.1.")
  end
end

function app.control(id, value)
  if id == ID_SCROLL then
    top = value + 1
    app.draw()
  end
end

function app.key(name)
  if (name == "up" or name == "down") and #rows > visible() then
    local page = visible()
    top = top + (name == "down" and page or -page)
    show()
  end
end

return app
