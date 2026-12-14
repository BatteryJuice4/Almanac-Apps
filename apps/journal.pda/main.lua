-- Journal: a page for every day, with a mood. Opens on today; the arrows go a day back or
-- on, the calendar shows which days have pages, and Find searches them all.
--
-- Each day is a Markdown file in the app's folder (PDA/appdata/journal/), named by date
-- so a computer lists them in order:
--   2026-12-09.md:  # Wednesday, December 9, 2026
--                   Mood: 4/5            (only when a mood is set)
--                   <blank line>
--                   the text
-- A page with no text and no mood is not kept.

local app = {}

local C_PREV, C_DATE, C_NEXT, C_MOOD_L, C_MOOD, C_TEXT, C_CAL, C_TODAY, C_WORDS = 1, 2, 3, 4,
  5, 6, 7, 8, 9
local C_MONTH, C_BACK, C_INFO = 20, 21, 22
local M_FIND, M_TODAY, M_DELETE, M_ABOUT = 1, 2, 3, 4
local MAX_TEXT = 4000

local W, H = 240, 240
local day = 0          -- the day shown, as days since 1970-01-01 (local)
local screen = "day"
local loaded = {text = "", mood = 0}

-- ---- Dates (days since 1970-01-01, proleptic Gregorian; H. Hinnant's algorithms) ------------

local function days_from_civil(y, m, d)
  y = m <= 2 and y - 1 or y
  local era = (y >= 0 and y or y - 399) // 400
  local yoe = y - era * 400
  local doy = (153 * (m + (m > 2 and -3 or 9)) + 2) // 5 + d - 1
  local doe = yoe * 365 + yoe // 4 - yoe // 100 + doy
  return era * 146097 + doe - 719468
end

local function civil_from_days(z)
  z = z + 719468
  local era = (z >= 0 and z or z - 146096) // 146097
  local doe = z - era * 146097
  local yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
  local y = yoe + era * 400
  local doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
  local mp = (5 * doy + 2) // 153
  local d = doy - (153 * mp + 2) // 5 + 1
  local m = mp + (mp < 10 and 3 or -9)
  return m <= 2 and y + 1 or y, m, d
end

local DAYS = {"Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"}
local MONTHS = {"January", "February", "March", "April", "May", "June", "July", "August",
                "September", "October", "November", "December"}

local function today()
  return pda.now() // 86400
end

local function weekday(z)
  return (z + 4) % 7 + 1 -- 1970-01-01 was a Thursday
end

local function file_of(z)
  local y, m, d = civil_from_days(z)
  return string.format("%04d-%02d-%02d.md", y, m, d)
end

local function long_date(z, in_file) -- a page's first line stays the same for everybody
  local y, m, d = civil_from_days(z)
  if in_file or pda.time_style().order == "mdy" then
    return string.format("%s, %s %d, %d", DAYS[weekday(z)], MONTHS[m], d, y)
  end
  return string.format("%s, %d %s %d", DAYS[weekday(z)], d, MONTHS[m], y)
end

local function short_date(z)
  local own = civil_from_days(z) == civil_from_days(today())
  return DAYS[weekday(z)]:sub(1, 3) .. " " .. pda.format(own and "day" or "long", z * 86400)
end

-- ---- Pages ----------------------------------------------------------------------------------

local function parse(data)
  local text, mood = data, 0
  text = text:gsub("^# [^\n]*\n", "", 1)
  local m = text:match("^Mood: (%d)/5\n")
  if m then
    mood = tonumber(m)
    text = text:gsub("^Mood: %d/5\n", "", 1)
  end
  text = text:gsub("^\n", "", 1):gsub("\n$", "")
  return {text = text, mood = mood}
end

local function read_page(z)
  local data = pda.read(file_of(z))
  return data and parse(data) or {text = "", mood = 0}
end

local function write_page(z, page)
  local name = file_of(z)
  if page.text:match("^%s*$") and page.mood == 0 then
    if pda.read(name) then pda.delete(name) end
    return
  end
  local out = "# " .. long_date(z, true) .. "\n"
  if page.mood > 0 then
    out = out .. string.format("Mood: %d/5\n", page.mood)
  end
  local ok, err = pda.write(name, out .. "\n" .. page.text .. "\n")
  if not ok then
    pda.alert("Journal", "The page could not be saved: " .. tostring(err), nil, "error")
  end
end

-- the days that have pages, as {[day number] = true}
local function page_days()
  local set = {}
  for _, name in ipairs(pda.files()) do
    local y, m, d = name:match("^(%d%d%d%d)%-(%d%d)%-(%d%d)%.md$")
    if y then
      set[days_from_civil(tonumber(y), tonumber(m), tonumber(d))] = true
    end
  end
  return set
end

local function words(s)
  local n = 0
  for _ in s:gmatch("%S+") do n = n + 1 end
  return n == 1 and "1 word" or string.format("%d words", n)
end

-- ---- Screens --------------------------------------------------------------------------------

local function current_page()
  return {text = pda.get(C_TEXT) or "", mood = pda.get(C_MOOD) or 0}
end

-- saves the day shown if it changed
local function save()
  if screen ~= "day" then return end
  local p = current_page()
  if p.text ~= loaded.text or p.mood ~= loaded.mood then
    write_page(day, p)
    loaded = p
  end
end

local function bottom_y()
  return H - 18
end

local function show_day(z)
  screen = "day"
  day = z
  loaded = read_page(z)
  pda.clear_controls()
  pda.title("Journal")
  pda.repeatbutton{id = C_PREV, x = 4, y = 21, w = 14, h = 14, style = "left"}
  pda.button{id = C_DATE, x = 22, y = 20, w = W - 44, text = long_date(z), frame = false}
  pda.repeatbutton{id = C_NEXT, x = W - 18, y = 21, w = 14, h = 14, style = "right"}
  pda.label{id = C_MOOD_L, x = 6, y = 40, text = "Mood", font = "bold"}
  pda.slider{id = C_MOOD, x = 46, y = 38, w = 90, min = 0, max = 5, value = loaded.mood,
             style = "stars"}
  pda.field{id = C_TEXT, x = 4, y = 58, w = W - 8, h = bottom_y() - 62, multiline = true,
            style = "boxed", text = loaded.text, max = MAX_TEXT}
  pda.button{id = C_CAL, x = 4, y = bottom_y(), text = "Calendar"}
  pda.button{id = C_TODAY, x = 66, y = bottom_y(), text = "Today"}
  pda.label{id = C_WORDS, x = 110, y = bottom_y() + 2, w = W - 114, text = words(loaded.text),
            align = "right", font = "small"}
  pda.focus(C_TEXT)
  pda.draw_controls()
end

local function mark_month(year, month, set)
  local first = days_from_civil(year, month, 1)
  local n = 0
  for d = 1, 31 do
    local z = first + d - 1
    local _, m2 = civil_from_days(z)
    if m2 ~= month then break end
    if set[z] then
      pda.checked(C_MONTH, d, true)
      n = n + 1
    end
  end
  pda.set(C_INFO, n == 0 and "No pages this month" or
          n == 1 and "1 page this month" or string.format("%d pages this month", n))
end

local function show_calendar()
  save()
  screen = "calendar"
  local y, m, d = civil_from_days(day)
  pda.clear_controls()
  pda.title("Journal")
  pda.month{id = C_MONTH, x = 8, y = 22, w = W - 16, h = 150, year = y, month = m, day = d}
  pda.label{id = C_INFO, x = 8, y = 178, w = W - 16, text = "", align = "center"}
  pda.button{id = C_BACK, x = 4, y = bottom_y(), text = "Back"}
  mark_month(y, m, page_days())
  pda.draw_controls()
end

local function find()
  save()
  local what = pda.prompt("Find", "Find in all pages:", "", "text", 40)
  if not what or what == "" then return end
  local needle = what:lower()
  local hits, items = {}, {}
  local names = pda.files()
  table.sort(names, function(a, b) return a > b end) -- newest first
  for _, name in ipairs(names) do
    local y, m, d = name:match("^(%d%d%d%d)%-(%d%d)%-(%d%d)%.md$")
    if y then
      local page = parse(pda.read(name) or "")
      local at = page.text:lower():find(needle, 1, true)
      if at then
        local z = days_from_civil(tonumber(y), tonumber(m), tonumber(d))
        local from = math.max(1, at - 12)
        local snip = page.text:sub(from, from + 40):gsub("%s+", " ")
        hits[#hits + 1] = z
        items[#items + 1] = short_date(z) .. ": " .. (from > 1 and "..." or "") .. snip
        if #hits >= 50 then break end
      end
    end
  end
  if #hits == 0 then
    pda.alert("Find", "No page has \"" .. what .. "\".")
    return
  end
  local i = pda.choose(string.format("Found on %d page%s", #hits, #hits == 1 and "" or "s"), items, 1)
  if i then show_day(hits[i]) end
end

-- ---- Events ---------------------------------------------------------------------------------

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.menu{
    {"Page", {M_FIND, "Find...", "F"}, {M_TODAY, "Go to Today", "T"},
     {M_DELETE, "Delete Page..."}},
    {"Options", {M_ABOUT, "About Journal"}},
  }
  if pda.API_REVISION < 15 then
    pda.title("Journal")
    pda.label{id = C_WORDS, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Journal needs a newer system (pda.h revision 15)."}
    return
  end
  local z = today()
  if pda.API_REVISION >= 41 then -- opened from a page the Find button found
    local y, m, d = (pda.find_target() or ""):match("^(%d%d%d%d)%-(%d%d)%-(%d%d)%.md$")
    if y then z = days_from_civil(tonumber(y), tonumber(m), tonumber(d)) end
  end
  show_day(z)
end

function app.stop()
  save()
end

function app.control(id, value)
  if screen == "day" then
    if id == C_PREV or id == C_NEXT then
      save()
      show_day(day + (id == C_PREV and -1 or 1))
    elseif id == C_DATE or id == C_CAL then
      show_calendar()
    elseif id == C_TODAY then
      save()
      show_day(today())
    elseif id == C_TEXT then
      pda.set(C_WORDS, words(value or ""))
    end
  elseif screen == "calendar" then
    if id == C_MONTH and value then
      if value.moved then
        mark_month(value.year, value.month, page_days())
      else
        show_day(days_from_civil(value.year, value.month, value.day))
      end
    elseif id == C_BACK then
      show_day(day)
    end
  end
end

function app.menu(id)
  if id == M_FIND then
    find()
  elseif id == M_TODAY then
    save()
    show_day(today())
  elseif id == M_DELETE then
    if screen ~= "day" then return end
    if pda.alert("Delete Page", "Delete the page for " .. long_date(day) .. "?",
                 "Delete|Cancel", "confirm") == 1 then
      pda.delete(file_of(day))
      show_day(day)
    end
  elseif id == M_ABOUT then
    pda.alert("About Journal", "A page for every day, kept as Markdown files in " ..
              "PDA/appdata/journal/ on the card. Deleting the app deletes them: keep them " ..
              "in your backups. Version 1.0.")
  end
end

return app
