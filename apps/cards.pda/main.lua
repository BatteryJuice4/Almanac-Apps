-- Cards: patience games played with the stylus. Solitaire (klondike.lua) and Spider
-- (spider.lua) for now; more card games later. Each deal has a number, so a game can be
-- played again (Game > Choose Game Number). The game in progress is kept when you leave
-- and comes back as you left it; Undo goes back as far as you like within a session.
--
-- Files in the app's folder: solitaire.sav / spider.sav (the game in progress), last (the
-- game played last), stats (games played and won).

local deck = require("deck")
local GAMES = {solitaire = require("klondike"), spider = require("spider")}
local ORDER = {"solitaire", "spider"}

local app = {}

local C_LIST, C_PLAY = 1, 2
local M_NEW, M_UNDO, M_RESTART, M_NUMBER, M_SWITCH, M_PREFS, M_STATS, M_HELP, M_ABOUT =
  1, 2, 3, 4, 5, 6, 7, 8, 9
local UNDO_MAX = 200

local W, H = 240, 240
local kind = nil      -- "solitaire" or "spider" while playing
local game, state = nil, nil
local undo = {}
local stats = {}

-- ---- Files ------------------------------------------------------------------------------------

local function load_stats()
  stats = {}
  for line in (pda.read("stats") or ""):gmatch("[^\n]+") do
    local k, p, w = line:match("^(%a+) (%d+) (%d+)$")
    if k then stats[k] = {played = tonumber(p), won = tonumber(w)} end
  end
  for _, k in ipairs(ORDER) do stats[k] = stats[k] or {played = 0, won = 0} end
end

local function save_stats()
  local out = {}
  for _, k in ipairs(ORDER) do
    out[#out + 1] = string.format("%s %d %d", k, stats[k].played, stats[k].won)
  end
  pda.write("stats", table.concat(out, "\n") .. "\n")
end

local function save_game()
  if not state or state.over then return end
  local sel = state.sel
  state.sel = nil
  pda.write(kind .. ".sav", deck.save(state))
  state.sel = sel
  pda.write("last", kind .. "\n")
end

-- ---- Playing ----------------------------------------------------------------------------------

local function options(k)
  if k == "solitaire" then return pda.setting("draw") == 2 end
  local n = pda.setting("suits")
  return n == 3 and 4 or n == 2 and 2 or 1
end

local function draw_status()
  local s = game.status(state)
  pda.fill_rect(W - pda.text_width(s, "small") - 10, 0, pda.text_width(s, "small") + 10, 15, pda.BG)
  pda.text(W - 2 - pda.text_width(s, "small"), 4, s, "small")
end

function app.draw()
  if not state then return end
  game.draw(state, W, H)
  draw_status()
end

local function begin(k, number, resume)
  kind, game = k, GAMES[k]
  undo = {}
  pda.clear_controls()
  pda.title(game.name)
  state = nil
  if resume then
    state = deck.load(pda.read(k .. ".sav") or "")
  end
  if not state then
    number = number or (string.unpack("<I4", pda.random_bytes(4)) % 1000000 + 1)
    state = game.new(number, options(k))
  end
  save_game()
  pda.draw_controls()
  app.draw()
end

local function new_game(number)
  begin(kind, number, false)
end

local function won()
  stats[kind].won = stats[kind].won + 1
  save_stats()
  state.over = true -- a won game is not kept
  pda.delete(kind .. ".sav")
  app.draw()
  local r = pda.alert("You Won", string.format("Game %d in %d moves. Play another?",
                      state.game, state.moves), "New Game|Not Now", "info")
  if r == 1 then new_game() end
end

function app.pen_down(x, y)
  if not state or state.over then return end
  local before = deck.copy(state)
  before.sel = nil
  local changed, msg = game.tap(state, x, y, W, H)
  if changed then
    if not state.counted then -- a game counts as played from its first move
      state.counted = true
      stats[kind].played = stats[kind].played + 1
      save_stats()
    end
    undo[#undo + 1] = before
    if #undo > UNDO_MAX then table.remove(undo, 1) end
    if game.can_finish(state) then game.finish(state) end
  end
  app.draw()
  if msg then pda.status(msg) end
  if changed then
    if game.won(state) then won() else save_game() end
  end
end

-- ---- Choosing a game --------------------------------------------------------------------------

local function choose_rows()
  local items = {}
  for _, k in ipairs(ORDER) do
    local st = stats[k]
    local mark = pda.read(k .. ".sav") and "  (in play)" or ""
    items[#items + 1] = string.format("%s%s\tWon %d of %d", GAMES[k].name, mark, st.won, st.played)
  end
  return items
end

local function show_choose()
  if state then save_game() end
  kind, game, state = nil, nil, nil
  pda.clear_controls()
  pda.title("Cards")
  pda.label{id = 3, x = 6, y = 22, text = "Choose a game", font = "bold"}
  pda.list{id = C_LIST, x = 0, y = 38, w = W, h = 60, items = choose_rows(), style = "columns",
           sel = 1}
  pda.button{id = C_PLAY, x = 4, y = H - 18, text = "Play", style = "default"}
  pda.label{id = 4, x = 8, y = 110, w = W - 16, h = 32, style = "wrap",
            text = "Tap a card to choose it, then tap where it goes."}
  pda.label{id = 5, x = 8, y = 144, w = W - 16, h = 32, style = "wrap",
            text = "Tap a chosen card again to send it home."}
  pda.draw_controls()
end

-- ---- Events -----------------------------------------------------------------------------------

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  pda.menu{
    {"Game", {M_NEW, "New Game", "N"}, {M_UNDO, "Undo", "U"}, {M_RESTART, "Deal Again"},
     {M_NUMBER, "Choose Game Number..."}, {M_SWITCH, "Choose Game...", "G"}},
    {"Options", {M_PREFS, "Preferences...", "P"}, {M_STATS, "Statistics"},
     {M_HELP, "How to Play"}, {M_ABOUT, "About Cards"}},
  }
  if pda.API_REVISION < 19 then
    pda.title("Cards")
    pda.label{id = 3, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Cards needs a newer system (pda.h revision 19)."}
    return
  end
  load_stats()
  local last = (pda.read("last") or ""):match("^(%a+)")
  if last and GAMES[last] and pda.read(last .. ".sav") then
    begin(last, nil, true)
  else
    show_choose()
  end
end

function app.stop()
  save_game()
end

function app.control(id)
  if id == C_PLAY then
    local k = ORDER[pda.get(C_LIST) or 1]
    begin(k, nil, pda.read(k .. ".sav") ~= nil)
  end
end

local HELP = {
  solitaire = "Build the columns down in alternating colours, and the four piles at the " ..
              "top up from the ace by suit. Only a king goes in an empty column. Tap the " ..
              "stock to turn cards; when it is empty, tap it to turn the pile over.",
  spider = "Build down regardless of suit; only cards of one suit in order move together. " ..
           "King to ace of one suit leaves the table. Tap the stock (bottom right) to deal " ..
           "a card onto every column. Clear all eight runs to win.",
}

function app.menu(id)
  if id == M_SWITCH then show_choose() return end
  if id == M_PREFS then
    if pda.settings_page() and state then pda.status("Changes start with the next game") end
    if state then app.draw() end
    return
  end
  if id == M_STATS then
    load_stats()
    local lines = {}
    for _, k in ipairs(ORDER) do
      local st = stats[k]
      local pct = st.played > 0 and math.floor(st.won * 100 / st.played + 0.5) or 0
      lines[#lines + 1] = string.format("%s: won %d of %d (%d%%)", GAMES[k].name, st.won, st.played, pct)
    end
    pda.alert("Statistics", table.concat(lines, "\n"))
    return
  end
  if id == M_ABOUT then
    pda.alert("About Cards", "Patience games: Solitaire and Spider, with more card games " ..
              "to come. Every deal has a number, so a good one can be played again. Version 1.0.")
    return
  end
  if not state then return end
  if id == M_NEW then
    new_game()
  elseif id == M_UNDO then
    if #undo > 0 then
      local counted = state.counted -- the game stays counted
      state = table.remove(undo)
      state.counted = counted
      save_game()
      app.draw()
    else
      pda.status("Nothing to undo")
    end
  elseif id == M_RESTART then
    begin(kind, state.game, false)
  elseif id == M_NUMBER then
    local n = pda.prompt_number and pda.prompt_number("Choose Game", "Game number:", state.game,
                                                    1, 1000000)
    if n then new_game(n) end
  elseif id == M_HELP then
    pda.alert("How to Play " .. game.name, HELP[kind])
  end
end

return app
