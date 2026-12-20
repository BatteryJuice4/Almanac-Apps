-- golf.lua: seven columns of five cards, all face up, and a stock. Move the top card of a
-- column onto the waste when it is one higher or one lower (suits don't matter; nothing
-- goes on a king, and an ace takes only a two). Tap the stock for a new waste card when
-- nothing fits. Clear every column to win.
local art = require("cardart")
local deck = require("deck")
local M = {}

M.name = "Golf"
local CW, CH, STEP = 32, 44, 34
local TOP, DY = 22, 14

local function col_x(i) return 2 + (i - 1) * STEP end

function M.new(game)
  local cards = {}
  for c = 0, 51 do cards[#cards + 1] = c end
  deck.shuffled(game, cards)
  local s = {game = game, moves = 0, tab = {}, stock = {}, waste = {}}
  local n = 1
  for i = 1, 7 do
    s.tab[i] = {}
    for _ = 1, 5 do s.tab[i][#s.tab[i] + 1] = cards[n] n = n + 1 end
  end
  s.waste[1] = cards[n]
  for k = 52, n + 1, -1 do s.stock[#s.stock + 1] = cards[k] end
  return s
end

local function left(s)
  local n = 0
  for i = 1, 7 do n = n + #s.tab[i] end
  return n
end

function M.won(s) return left(s) == 0 end

function M.can_finish() return false end

local function fits(waste_top, c)
  local w = art.rank(waste_top)
  if w == 13 then return false end
  return math.abs(art.rank(c) - w) == 1
end

-- ---- Layout and drawing -------------------------------------------------------------------

local function row_y(h) return h - CH - 6 end

function M.draw(s, w, h)
  pda.fill_rect(0, 18, w, h - 18, pda.BG)
  for i = 1, 7 do
    local t = s.tab[i]
    if #t == 0 then art.slot(col_x(i), TOP, CW, CH) end
    for k = 1, #t do art.face(t[k], col_x(i), TOP + (k - 1) * DY, CW, CH) end
  end
  local by = row_y(h)
  if #s.stock > 0 then art.back(col_x(1), by, CW, CH) else art.slot(col_x(1), by, CW, CH) end
  local n = math.min(4, #s.waste) -- the last few, fanned
  for k = 1, n do
    art.face(s.waste[#s.waste - n + k], col_x(2) + 4 + (k - 1) * 13, by, CW, CH)
  end
  local note = string.format("%d left   %d in stock", left(s), #s.stock)
  pda.text(col_x(5) - 6, by + CH // 2 - 5, note, "small")
end

-- what the keys can reach: each column's last card and the stock
function M.places(s, w, h)
  local out = {{col_x(1), row_y(h), CW, CH}}
  for i = 1, 7 do
    if #s.tab[i] > 0 then out[#out + 1] = {col_x(i), TOP + (#s.tab[i] - 1) * DY, CW, CH} end
  end
  return out
end

local function hit(s, x, y, h)
  local i = (x - 2) // STEP + 1
  local by = row_y(h)
  if y >= by and y < by + CH then
    if i == 1 then return "stock" end
    return nil
  end
  if i < 1 or i > 7 then return nil end
  local t = s.tab[i]
  if #t == 0 then return nil end
  local ty = TOP + (#t - 1) * DY
  if y >= TOP and y < ty + CH then return "col", i end -- any tap on a column means its top card
end

function M.tap(s, x, y, w, h)
  local what, i = hit(s, x, y, h)
  if what == "stock" then
    if #s.stock == 0 then return false, "The stock is empty." end
    s.waste[#s.waste + 1] = table.remove(s.stock)
    s.moves = s.moves + 1
    return true
  end
  if what == "col" then
    local c = s.tab[i][#s.tab[i]]
    if not fits(s.waste[#s.waste], c) then
      return false, "Only a card one higher or lower goes on the waste."
    end
    s.waste[#s.waste + 1] = table.remove(s.tab[i])
    s.moves = s.moves + 1
    return true
  end
  return false
end

function M.status(s)
  return string.format("Game %d   %d move%s", s.game, s.moves, s.moves == 1 and "" or "s")
end

return M
