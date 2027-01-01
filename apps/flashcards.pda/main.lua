-- Flashcards: decks of question-and-answer cards, studied with Leitner boxes. A card you
-- know moves up a box and comes back later (1, 2, 4, 8, then 16 days); one you miss goes
-- back to box 1 and comes back today. New cards join a few a day.
--
-- Files, in the app's folder (PDA/appdata/flashcards/):
--   <Deck>.tsv   the cards, one a line: front, a tab, back (Anki's "plain text" export;
--                lines starting with # are skipped; \n in a side is a new line)
--   <Deck>.box   progress, one a line: box (1-5), the day it is due (days since 1970),
--                a tab, the card's front
-- Copy .tsv files there from a computer to add decks; the deck is named after the file.
--
-- Version 1.1 (2026-12-31): text sent to it (Send To, from Reader's Show Reading or any app) becomes a
-- new card, its first line the front and the rest the back; a Speak button reads the card aloud with
-- the system's voices (Japanese text in the Japanese voice), and "Read cards aloud" does it by itself.

local app = {}

local INTERVALS = {1, 2, 4, 8, 16}
local NEW_LIMITS = {5, 10, 20, math.huge}

local C_LIST, C_STUDY, C_NEWDECK, C_CARDS, C_INFO = 1, 2, 3, 4, 5
local C_SHOW, C_AGAIN, C_GOOD, C_STOP, C_COUNT, C_SPEAK = 10, 11, 12, 13, 14, 15
local C_CLIST, C_NEWCARD, C_BACK = 20, 21, 22
local C_FRONT_L, C_FRONT, C_BACK_L, C_BACKF, C_OK, C_CANCEL, C_DEL = 30, 31, 32, 33, 34, 35, 36
local M_NEWDECK, M_RENAME, M_DELDECK, M_RESET, M_PREFS, M_ABOUT = 1, 2, 3, 4, 5, 6

local W, H = 240, 240
local screen = "decks"
local decks = {}      -- {name, file, cards = {{front, back}}, boxes = {[front] = {box, due}}}
local deck = nil      -- the deck being studied or edited
local queue, pos, answered, right = {}, 1, false, 0
local editing = nil   -- index of the card edited, nil for a new one
local missed = {}     -- fronts missed this session (not "right the first time")
local studied = 0     -- cards in the session (a missed card comes round again: once here)
local shared = nil    -- {front, back} sent to the app, waiting for its deck
local voice = nil     -- the voice open ("ja" or "": the user's own), nil: none

-- ---- Files ------------------------------------------------------------------------------------

local function today()
  return pda.now() // 86400
end

local function unesc(s)
  return (s:gsub("\\n", "\n"))
end

local function esc(s)
  return (s:gsub("\r", ""):gsub("\t", " "):gsub("\n", "\\n"))
end

local function load_deck(file)
  local d = {file = file, name = file:gsub("%.tsv$", ""):gsub("_", " "), cards = {}, boxes = {}}
  for line in (pda.read(file) or ""):gmatch("[^\n]+") do
    line = line:gsub("\r$", "")
    if not line:match("^#") then
      local f, b = line:match("^([^\t]*)\t([^\t]*)")
      if f and f ~= "" then
        d.cards[#d.cards + 1] = {front = unesc(f), back = unesc(b)}
      end
    end
  end
  local bf = file:gsub("%.tsv$", ".box")
  for line in (pda.read(bf) or ""):gmatch("[^\n]+") do
    local box, due, front = line:match("^(%d+) (%-?%d+)\t(.*)$")
    if box then
      d.boxes[unesc(front)] = {box = tonumber(box), due = tonumber(due)}
    end
  end
  return d
end

local function save_cards(d)
  local out = {}
  for _, c in ipairs(d.cards) do
    out[#out + 1] = esc(c.front) .. "\t" .. esc(c.back)
  end
  pda.write(d.file, table.concat(out, "\n") .. "\n")
end

local function save_boxes(d)
  local out = {}
  for _, c in ipairs(d.cards) do
    local b = d.boxes[c.front]
    if b then
      out[#out + 1] = string.format("%d %d\t%s", b.box, b.due, esc(c.front))
    end
  end
  pda.write(d.file:gsub("%.tsv$", ".box"), table.concat(out, "\n") .. "\n")
end

local EXAMPLE = {
  {"Capital of Canada", "Ottawa"}, {"Capital of Australia", "Canberra"},
  {"Capital of Japan", "Tokyo"}, {"Capital of Kenya", "Nairobi"},
  {"Capital of Brazil", "Brasilia"}, {"Capital of Norway", "Oslo"},
  {"Capital of Peru", "Lima"}, {"Capital of Egypt", "Cairo"},
}

local function load_all()
  decks = {}
  local names = pda.files()
  local any = false
  for _, n in ipairs(names) do
    if n:match("%.tsv$") then any = true end
  end
  if not any and not pda.read("started") then
    local d = {file = "Capitals.tsv", cards = {}}
    for _, c in ipairs(EXAMPLE) do
      d.cards[#d.cards + 1] = {front = c[1], back = c[2]}
    end
    save_cards(d)
    pda.write("started", "1\n") -- the example comes once; deleting it is fine
    names = pda.files()
  end
  table.sort(names)
  for _, n in ipairs(names) do
    if n:match("%.tsv$") then
      decks[#decks + 1] = load_deck(n)
    end
  end
end

-- cards due today: those whose day has come, then up to the day's new ones
local function due_cards(d)
  local t, due, fresh = today(), {}, {}
  for _, c in ipairs(d.cards) do
    local b = d.boxes[c.front]
    if b then
      if b.due <= t then due[#due + 1] = c end
    else
      fresh[#fresh + 1] = c
    end
  end
  local limit = NEW_LIMITS[pda.setting("new_per_day") or 2] -- a choice counts from 1
  for i = 1, math.min(#fresh, limit) do
    due[#due + 1] = fresh[i]
  end
  return due
end

-- the same order all day, a different one the next (no clock-dependent randomness)
local function shuffle(list)
  local seed = today() * 7919 + #list
  for i = #list, 2, -1 do
    seed = (seed * 1103515245 + 12345) % 2147483648
    local j = seed % i + 1
    list[i], list[j] = list[j], list[i]
  end
end

-- ---- Reading aloud (pda.h revision 75) ----------------------------------------------------------

local function can_speak()
  return pda.API_REVISION >= 75 and pda.feature("speaker")
end

-- Japanese if it has kana or kanji (UTF-8 E3 81-83 kana, E4-E9 kanji), else the user's own voice
local function lang_of(text)
  if text:find("\xE3[\x81-\x83]") or text:find("[\xE4-\xE9][\x80-\xBF][\x80-\xBF]") then
    return "ja"
  end
  return ""
end

local function speak(text)
  if not can_speak() or not text or text:match("^%s*$") then return end
  local want = lang_of(text)
  if voice ~= want then
    if voice then pda.speech_close() end
    voice = nil
    local ok, why = pda.speech_open(want)
    if not ok then
      pda.alert("Flashcards", why == "no voice" and
                "No voice for this card on the memory card. Add voices in Settings > Voices." or
                "The voice could not be opened (" .. tostring(why) .. ").", nil, "warning")
      return
    end
    voice = want
  end
  pda.speech_stop()
  local t = text:gsub("\n", want == "ja" and "。" or ". ") -- a pause between a side's lines
  if #t > 480 then t = t:sub(1, 480):gsub("[\xC0-\xFF][\x80-\xBF]*$", "") end -- whole characters
  pda.speech_say(t, 1)
end

local function speak_card()
  local c = queue[pos]
  if c then speak(answered and c.back or c.front) end
end

-- ---- Drawing -----------------------------------------------------------------------------------

-- word-wrapped lines of s for width w
local function wrap(s, font, w)
  local lines = {}
  for para in (s .. "\n"):gmatch("([^\n]*)\n") do
    local line = ""
    for word in para:gmatch("%S+") do
      local try = line == "" and word or (line .. " " .. word)
      if pda.text_width(try, font) <= w or line == "" then
        line = try
      else
        lines[#lines + 1] = line
        line = word
      end
    end
    lines[#lines + 1] = line
  end
  return lines
end

local function draw_centered(s, font, top, bottom)
  local lines = wrap(s, font, W - 24)
  local lh = pda.font_height(font) + 2
  local max = math.max(1, (bottom - top) // lh)
  local n = math.min(#lines, max)
  local y = top + ((bottom - top) - n * lh) // 2
  for i = 1, n do
    local l = lines[i]
    if i == max and #lines > max then l = l .. "..." end
    pda.text((W - pda.text_width(l, font)) // 2, y, l, font)
    y = y + lh
  end
end

function app.draw()
  if screen ~= "study" or not queue[pos] then return end
  local c = queue[pos]
  local mid = 120
  pda.fill_rect(0, 36, W, H - 36 - 20, pda.BG)
  draw_centered(c.front, "large", 38, answered and mid - 4 or H - 22)
  if answered then
    pda.line(20, mid, W - 21, mid, pda.FRAME)
    draw_centered(c.back, "large", mid + 4, H - 22)
  end
end

-- ---- Screens -----------------------------------------------------------------------------------

local function bottom_y() return H - 18 end

local function deck_rows()
  local items = {}
  for _, d in ipairs(decks) do
    items[#items + 1] = string.format("%s\t%d due of %d", d.name, #due_cards(d), #d.cards)
  end
  return items
end

local show_decks, show_cards

function show_decks(sel)
  screen = "decks"
  deck = nil
  pda.clear_controls()
  pda.title("Flashcards")
  pda.list{id = C_LIST, x = 0, y = 20, w = W, h = bottom_y() - 24, items = deck_rows(),
           style = "columns", sel = sel or (#decks > 0 and 1 or nil)}
  pda.row_menu(C_LIST, {"Study", "Edit Cards", "Rename...", "Delete..."})
  pda.button{id = C_STUDY, x = 4, y = bottom_y(), text = "Study", style = "default"}
  pda.button{id = C_CARDS, x = 50, y = bottom_y(), text = "Cards"}
  pda.button{id = C_NEWDECK, x = 94, y = bottom_y(), text = "New Deck"}
  if #decks == 0 then
    pda.label{id = C_INFO, x = 12, y = 70, w = W - 24, h = 44, style = "wrap",
              text = "No decks. Choose New Deck, or copy .tsv files to the app's folder."}
  end
  pda.draw_controls()
end

local function selected_deck()
  local i = pda.get(C_LIST)
  return i and decks[i], i
end

local function study_buttons()
  pda.show(C_SHOW, not answered)
  pda.show(C_AGAIN, answered)
  pda.show(C_GOOD, answered)
  pda.draw_controls() -- a hidden button is not wiped by itself
  if pda.setting("speak") then speak_card() end
end

local function finish()
  save_boxes(deck)
  local n = studied
  pda.alert("Done for Today", string.format("%d card%s, %d right the first time. ",
            n, n == 1 and "" or "s", right) .. "Come back tomorrow for more.")
  local i
  for k, d in ipairs(decks) do if d == deck then i = k end end
  show_decks(i)
end

local function next_card()
  answered = false
  if pos > #queue then
    finish()
    return
  end
  pda.set(C_COUNT, string.format("%d of %d", pos, #queue))
  study_buttons()
  app.draw()
end

local function show_study(d)
  deck = d
  queue = due_cards(d)
  if #queue == 0 then
    pda.alert("Flashcards", "Nothing to study in " .. d.name .. " today.")
    return
  end
  if pda.setting("shuffle") then shuffle(queue) end
  screen = "study"
  pos, right, missed, studied = 1, 0, {}, #queue
  pda.clear_controls()
  pda.title(d.name)
  pda.label{id = C_COUNT, x = W - 84, y = 20, w = 80, text = "", align = "right", font = "small"}
  pda.button{id = C_SHOW, x = (W - 90) // 2, y = bottom_y(), w = 90, text = "Show Answer",
             style = "default"}
  pda.button{id = C_AGAIN, x = 30, y = bottom_y(), w = 70, text = "Again"}
  pda.button{id = C_GOOD, x = W - 100, y = bottom_y(), w = 70, text = "Got It", style = "default"}
  pda.button{id = C_STOP, x = 4, y = 20, text = "Stop", frame = false}
  if can_speak() then
    pda.button{id = C_SPEAK, x = 48, y = 20, text = "Speak", frame = false}
  end
  pda.draw_controls()
  next_card()
end


local function grade(good)
  local c = queue[pos]
  local b = deck.boxes[c.front] or {box = 1, due = today()}
  if good then
    if not missed[c.front] then right = right + 1 end
    b.box = math.min(#INTERVALS, (deck.boxes[c.front] and b.box + 1) or 1)
    b.due = today() + INTERVALS[b.box]
  else
    missed[c.front] = true
    b.box, b.due = 1, today()
    queue[#queue + 1] = c -- again before the end
  end
  deck.boxes[c.front] = b
  pos = pos + 1
  next_card()
end

function show_cards(d, sel)
  screen = "cards"
  deck = d
  pda.clear_controls()
  pda.title(d.name)
  local items = {}
  for _, c in ipairs(d.cards) do
    items[#items + 1] = c.front:gsub("\n", " ")
  end
  pda.list{id = C_CLIST, x = 0, y = 20, w = W, h = bottom_y() - 24, items = items, sel = sel}
  pda.button{id = C_BACK, x = 4, y = bottom_y(), text = "Done"}
  pda.button{id = C_NEWCARD, x = 46, y = bottom_y(), text = "New Card"}
  pda.label{id = C_INFO, x = 110, y = bottom_y() + 2, w = W - 114, align = "right",
            font = "small", text = #d.cards == 1 and "1 card" or (#d.cards .. " cards")}
  pda.draw_controls()
end

local function show_edit(i, new)
  screen = "edit"
  editing = i
  local c = i and deck.cards[i] or new or {front = "", back = ""}
  pda.clear_controls()
  pda.title(i and "Edit Card" or "New Card")
  local fh = (bottom_y() - 24 - 36) // 2
  pda.label{id = C_FRONT_L, x = 4, y = 22, text = "Front", font = "bold"}
  pda.field{id = C_FRONT, x = 4, y = 36, w = W - 8, h = fh, multiline = true, style = "boxed",
            text = c.front, max = 300}
  pda.label{id = C_BACK_L, x = 4, y = 40 + fh, text = "Back", font = "bold"}
  pda.field{id = C_BACKF, x = 4, y = 54 + fh, w = W - 8, h = fh, multiline = true,
            style = "boxed", text = c.back, max = 300}
  pda.button{id = C_OK, x = 4, y = bottom_y(), text = "OK", style = "default"}
  pda.button{id = C_CANCEL, x = 40, y = bottom_y(), text = "Cancel"}
  if i then pda.button{id = C_DEL, x = 92, y = bottom_y(), text = "Delete"} end
  pda.focus(C_FRONT)
  pda.draw_controls()
end

-- ---- Decks -------------------------------------------------------------------------------------

local function file_name(name)
  local f = name:gsub("[^%w%-%. ]", ""):gsub(" ", "_")
  return f ~= "" and (f:sub(1, 27) .. ".tsv") or nil
end

local function new_deck()
  local name = pda.prompt("New Deck", "Name:", "", "text", 27)
  if not name or name == "" then return end
  local f = file_name(name)
  if not f or pda.read(f) then
    pda.alert("Flashcards", "Choose another name (letters, digits, spaces).", nil, "warning")
    return
  end
  local d = {file = f, name = f:gsub("%.tsv$", ""):gsub("_", " "), cards = {}, boxes = {}}
  save_cards(d)
  load_all()
  for _, x in ipairs(decks) do
    if x.file == f then show_cards(x) return end
  end
end

local function rename_deck(d)
  local name = pda.prompt("Rename Deck", "Name:", d.name, "text", 27)
  if not name or name == "" or name == d.name then return end
  local f = file_name(name)
  if not f or pda.read(f) then
    pda.alert("Flashcards", "Choose another name (letters, digits, spaces).", nil, "warning")
    return
  end
  local old = d.file
  d.file = f
  save_cards(d)
  save_boxes(d)
  pda.delete(old)
  pda.delete((old:gsub("%.tsv$", ".box")))
  load_all()
  show_decks()
end

local function delete_deck(d)
  if pda.alert("Delete Deck", "Delete " .. d.name .. " and its " .. #d.cards .. " cards?",
               "Delete|Cancel", "confirm") == 1 then
    pda.delete(d.file)
    pda.delete((d.file:gsub("%.tsv$", ".box")))
    load_all()
    show_decks()
  end
end

-- opened from a card the Find button found: its deck's cards, with it chosen
local function found()
  local file, pos = pda.find_target()
  for _, d in ipairs(file and decks or {}) do
    if d.file == file then
      local text = pda.read(file) or ""
      local from = pos
      while from > 1 and text:byte(from - 1) ~= 10 do from = from - 1 end
      local front = unesc(text:match("^([^\t\n]*)", from) or "")
      for i, c in ipairs(d.cards) do
        if c.front == front then show_cards(d, i) return end
      end
      show_cards(d)
      return
    end
  end
end

-- sent to the app (Send To): the deck to add it to, then the new card to check and save
local function take_shared()
  if pda.API_REVISION < 45 or pda.launch_reason() ~= "share" then return false end
  local text = pda.launch_text() or ""
  local front, back = text:match("^([^\n]*)\n?(.*)$")
  front = (front or ""):gsub("\t", " "):sub(1, 300)
  back = (back or ""):gsub("\t", " "):gsub("^%s+", ""):gsub("%s+$", ""):sub(1, 300)
  if front:match("^%s*$") then return false end
  local items = {}
  for _, d in ipairs(decks) do items[#items + 1] = d.name end
  items[#items + 1] = "New Deck..."
  local last = (pda.read("last") or ""):gsub("%s+$", "")
  local sel = #items
  for k, d in ipairs(decks) do if d.file == last then sel = k end end
  local k = pda.choose("Add to Deck", items, sel)
  if not k then return false end
  if k > #decks then
    new_deck() -- shows the new deck's cards when it was made
    if screen ~= "cards" then return false end
  else
    deck = decks[k]
  end
  pda.write("last", deck.file .. "\n")
  show_edit(nil, {front = front, back = back})
  return true
end

-- ---- Events ------------------------------------------------------------------------------------

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.menu{
    {"Deck", {M_NEWDECK, "New Deck...", "N"}, {M_RENAME, "Rename Deck..."},
     {M_DELDECK, "Delete Deck..."}, {M_RESET, "Start Deck Over..."}},
    {"Options", {M_PREFS, "Preferences...", "P"}, {M_ABOUT, "About Flashcards"}},
  }
  if pda.API_REVISION < 19 then
    pda.title("Flashcards")
    pda.label{id = C_INFO, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Flashcards needs a newer system (pda.h revision 19)."}
    return
  end
  load_all()
  show_decks()
  if take_shared() then return end
  if pda.API_REVISION >= 41 then found() end
end

function app.stop()
  if screen == "study" and deck then save_boxes(deck) end
  if voice then pda.speech_close() end
end

function app.control(id, value)
  if screen == "decks" then
    local d = selected_deck()
    if id == C_STUDY and d then show_study(d)
    elseif id == C_CARDS and d then show_cards(d)
    elseif id == C_NEWDECK then new_deck() end
  elseif screen == "study" then
    if id == C_SHOW then
      answered = true
      study_buttons()
      app.draw()
    elseif id == C_AGAIN then grade(false)
    elseif id == C_GOOD then grade(true)
    elseif id == C_SPEAK then speak_card()
    elseif id == C_STOP then
      save_boxes(deck)
      show_decks()
    end
  elseif screen == "cards" then
    if id == C_CLIST and value then show_edit(value)
    elseif id == C_NEWCARD then show_edit(nil)
    elseif id == C_BACK then
      local i
      for k, d in ipairs(decks) do if d == deck then i = k end end
      show_decks(i)
    end
  elseif screen == "edit" then
    if id == C_OK then
      local f, b = pda.get(C_FRONT) or "", pda.get(C_BACKF) or ""
      if f:match("^%s*$") then
        pda.alert("Flashcards", "The front needs something on it.", nil, "warning")
        return
      end
      for k, c in ipairs(deck.cards) do
        if c.front == f and k ~= editing then
          pda.alert("Flashcards", "Another card has the same front.", nil, "warning")
          return
        end
      end
      if editing then
        local old = deck.cards[editing].front
        if old ~= f then -- the progress follows the card
          deck.boxes[f] = deck.boxes[old]
          deck.boxes[old] = nil
        end
        deck.cards[editing] = {front = f, back = b}
      else
        deck.cards[#deck.cards + 1] = {front = f, back = b}
      end
      save_cards(deck)
      save_boxes(deck)
      show_cards(deck, editing or #deck.cards)
    elseif id == C_CANCEL then
      show_cards(deck, editing)
    elseif id == C_DEL then
      table.remove(deck.cards, editing)
      save_cards(deck)
      save_boxes(deck)
      show_cards(deck)
    end
  end
end

function app.row_menu(id, row, item)
  local d = decks[row]
  if id ~= C_LIST or not d then return end
  if item == 1 then show_study(d)
  elseif item == 2 then show_cards(d)
  elseif item == 3 then rename_deck(d)
  elseif item == 4 then delete_deck(d) end
end

function app.key(name)
  if screen == "study" and (name == "up" or name == "down") then
    -- the buttons by hardware: up shows the answer or says "again", down "got it"
    if not answered then app.control(C_SHOW, true)
    elseif name == "down" then grade(true) else grade(false) end
  end
end

function app.menu(id)
  local d = deck or (screen == "decks" and selected_deck())
  if id == M_NEWDECK then
    new_deck()
  elseif id == M_RENAME and d then
    rename_deck(d)
  elseif id == M_DELDECK and d then
    delete_deck(d)
  elseif id == M_RESET and d then
    if pda.alert("Start Over", "Forget what you learned in " .. d.name .. "? The cards stay.",
                 "Start Over|Cancel", "confirm") == 1 then
      d.boxes = {}
      pda.delete((d.file:gsub("%.tsv$", ".box")))
      show_decks()
    end
  elseif id == M_PREFS then
    pda.settings_page()
    if screen == "decks" then show_decks(select(2, selected_deck())) end
  elseif id == M_ABOUT then
    pda.alert("About Flashcards", "Cards come back when you are about to forget them: 1, " ..
              "2, 4, 8 and 16 days after a right answer. Decks are .tsv files in " ..
              "PDA/appdata/flashcards/ (Anki's plain text export works). Send To adds a card " ..
              "from another app: its first line is the front. Version 1.1.")
  end
end

return app
