-- pyramid.lua: 28 cards in a pyramid of seven rows, the rest in a stock. Take away two
-- uncovered cards that add up to 13 (jack 11, queen 12, a king alone), using the top of
-- the waste too. The stock turns one card at a time, and the waste can be turned over
-- twice. Clear the pyramid to win.
--
-- state.pyr holds the 28 places, row by row (false once taken away); state.sel is the
-- chosen card: {from = "pyr", i = place} or {from = "waste"}.
local art = require("cardart")
local deck = require("deck")
local M = {}

M.name = "Pyramid"
local CW, CH = 28, 38
local XSTEP, YSTEP, TOP = 30, 19, 20
local PASSES = 3

local function place(r, k) return r * (r - 1) // 2 + k end -- row r (1..7), card k (1..r)

function M.new(game)
  local cards = {}
  for c = 0, 51 do cards[#cards + 1] = c end
  deck.shuffled(game, cards)
  local s = {game = game, moves = 0, pyr = {}, stock = {}, waste = {}, pass = 1, gone = 0}
  for n = 1, 28 do s.pyr[n] = cards[n] end
  for n = 52, 29, -1 do s.stock[#s.stock + 1] = cards[n] end
  return s
end

function M.won(s) return s.gone == 28 end

local function free(s, r, k)
  if not s.pyr[place(r, k)] then return false end
  if r == 7 then return true end
  return not s.pyr[place(r + 1, k)] and not s.pyr[place(r + 1, k + 1)]
end

local function card_of(s, sel)
  if sel.from == "waste" then return s.waste[#s.waste] end
  return s.pyr[sel.i]
end

local function remove(s, sel)
  if sel.from == "waste" then
    table.remove(s.waste)
  else
    s.pyr[sel.i] = false
    s.gone = s.gone + 1
  end
end

local function turn(s)
  if #s.stock > 0 then
    s.waste[#s.waste + 1] = table.remove(s.stock)
  elseif #s.waste > 0 and s.pass < PASSES then
    while #s.waste > 0 do s.stock[#s.stock + 1] = table.remove(s.waste) end
    s.pass = s.pass + 1
  elseif #s.waste > 0 then
    return false, "The waste has been turned over twice already."
  else
    return false
  end
  s.moves = s.moves + 1
  return true
end

function M.can_finish() return false end

-- ---- Layout and drawing -------------------------------------------------------------------

local function card_xy(r, k, w)
  local x0 = (w - (r * XSTEP - (XSTEP - CW))) // 2
  return x0 + (k - 1) * XSTEP, TOP + (r - 1) * YSTEP
end

local function row_y(h) return h - CH - 6 end

function M.draw(s, w, h)
  pda.fill_rect(0, 18, w, h - 18, pda.BG)
  for r = 1, 7 do
    for k = 1, r do
      local c = s.pyr[place(r, k)]
      if c then
        local x, y = card_xy(r, k, w)
        art.face(c, x, y, CW, CH, s.sel and s.sel.from == "pyr" and s.sel.i == place(r, k))
      end
    end
  end
  local by = row_y(h)
  if #s.stock > 0 then
    art.back(8, by, CW, CH)
  else
    art.slot(8, by, CW, CH, s.pass < PASSES and #s.waste > 0 and "O" or nil)
  end
  if #s.waste > 0 then
    art.face(s.waste[#s.waste], 42, by, CW, CH, s.sel and s.sel.from == "waste")
  else
    art.slot(42, by, CW, CH)
  end
  local note = string.format("%d left   pass %d of %d", 28 - s.gone, s.pass, PASSES)
  pda.text(80, by + CH // 2 - 5, note, "small")
end

-- what the keys can reach: the uncovered cards, the stock and the waste
function M.places(s, w, h)
  local by = row_y(h)
  local out = {{8, by, CW, CH}}
  if #s.waste > 0 then out[2] = {42, by, CW, CH} end
  for r = 1, 7 do
    for k = 1, r do
      if free(s, r, k) then
        local x, y = card_xy(r, k, w)
        out[#out + 1] = {x, y, CW, CH}
      end
    end
  end
  return out
end

local function hit(s, x, y, w, h)
  local by = row_y(h)
  if y >= by and y < by + CH then
    if x >= 8 and x < 8 + CW then return "stock" end
    if x >= 42 and x < 42 + CW then return "waste" end
    return nil
  end
  -- the lowest rows are drawn last, on top, so they are found first
  for r = 7, 1, -1 do
    for k = 1, r do
      if s.pyr[place(r, k)] then
        local cx, cy = card_xy(r, k, w)
        if x >= cx and x < cx + CW and y >= cy and y < cy + CH then return "pyr", r, k end
      end
    end
  end
end

function M.tap(s, x, y, w, h)
  local what, r, k = hit(s, x, y, w, h)
  if what == "stock" then
    s.sel = nil
    return turn(s)
  end
  local pick
  if what == "waste" and #s.waste > 0 then
    pick = {from = "waste"}
  elseif what == "pyr" then
    if not free(s, r, k) then
      s.sel = nil
      return false, "That card is covered."
    end
    pick = {from = "pyr", i = place(r, k)}
  else
    s.sel = nil
    return false
  end
  local c = card_of(s, pick)
  if art.rank(c) == 13 then -- a king goes by itself
    s.sel = nil
    remove(s, pick)
    s.moves = s.moves + 1
    return true
  end
  local sel = s.sel
  s.sel = nil
  if sel and not (sel.from == pick.from and sel.i == pick.i) then
    if art.rank(card_of(s, sel)) + art.rank(c) == 13 then
      -- the waste card first, so the other place is still right
      if pick.from == "waste" then remove(s, pick) remove(s, sel)
      else remove(s, sel) remove(s, pick) end
      s.moves = s.moves + 1
      return true
    end
    s.sel = pick
    return false, "Those two do not add up to 13."
  elseif not sel then
    s.sel = pick
  end
  return false
end

function M.status(s)
  return string.format("Game %d   %d move%s", s.game, s.moves, s.moves == 1 and "" or "s")
end

return M
