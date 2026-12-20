-- spider.lua: two decks in ten columns. Build down regardless of suit, but only a run of
-- one suit moves together; a full run from king to ace of one suit leaves the table. Tap
-- the stock to deal a card onto every column (not while a column is empty). One, two or
-- four suits (Preferences): with fewer suits the 104 cards repeat them.
local art = require("cardart")
local deck = require("deck")
local M = {}

M.name = "Spider"
local CW, CH, STEP = 22, 32, 24
local TOP = 20

local function col_x(i) return 1 + (i - 1) * STEP end

local SUITS = {[1] = {0}, [2] = {0, 1}, [4] = {0, 1, 2, 3}}

function M.new(game, nsuits)
  local suits = SUITS[nsuits] or SUITS[1]
  local cards = {}
  for k = 1, 104 do
    local s = suits[(k - 1) % #suits + 1]
    cards[k] = s * 13 + ((k - 1) // #suits) % 13
  end
  deck.shuffled(game, cards)
  local st = {game = game, suits = #suits, moves = 0, stock = {}, done = {}, tab = {}}
  local n = 1
  for i = 1, 10 do
    local t = {down = {}, up = {}}
    local count = i <= 4 and 6 or 5
    for _ = 1, count - 1 do t.down[#t.down + 1] = cards[n] n = n + 1 end
    t.up[1] = cards[n] n = n + 1
    st.tab[i] = t
  end
  for k = n, 104 do st.stock[#st.stock + 1] = cards[k] end
  return st
end

function M.won(s) return #s.done == 8 end

local function top(t) return t[#t] end

-- whether up[k..] is a run of one suit going down by one
local function run_from(up, k)
  for j = k + 1, #up do
    if art.suit(up[j]) ~= art.suit(up[j - 1]) or art.rank(up[j]) ~= art.rank(up[j - 1]) - 1 then
      return false
    end
  end
  return true
end

local function flip(t)
  if #t.up == 0 and #t.down > 0 then t.up[1] = table.remove(t.down) end
end

-- a finished king-to-ace run of one suit on top of a column leaves it
local function collect(s, i)
  local up = s.tab[i].up
  if #up >= 13 and art.rank(up[#up]) == 1 and art.rank(up[#up - 12]) == 13 and run_from(up, #up - 12) then
    s.done[#s.done + 1] = up[#up - 12]
    for _ = 1, 13 do table.remove(up) end
    flip(s.tab[i])
  end
end

local function move(s, sel, i)
  if sel.i == i then return false end
  local from, to = s.tab[sel.i], s.tab[i]
  local c = from.up[sel.k]
  local tp = top(to.up)
  if tp and art.rank(tp) ~= art.rank(c) + 1 then return false end
  if not tp and #to.down > 0 then return false end
  for k = sel.k, #from.up do to.up[#to.up + 1] = from.up[k] end
  for _ = sel.k, #from.up do table.remove(from.up) end
  flip(from)
  s.moves = s.moves + 1
  collect(s, i)
  return true
end

-- the best place for a tapped run: on the same suit, else any card one higher, else empty
local function auto(s, sel)
  local c = s.tab[sel.i].up[sel.k]
  local best, score = nil, -1
  for i = 1, 10 do
    if i ~= sel.i then
      local t = s.tab[i]
      local tp = top(t.up)
      local sc = -1
      if tp and art.rank(tp) == art.rank(c) + 1 then
        sc = art.suit(tp) == art.suit(c) and 3 or 2
      elseif not tp and #t.down == 0 and sel.k > 1 then
        sc = 1
      end
      if sc > score then best, score = i, sc end
    end
  end
  return best and score > 0 and move(s, sel, best) or false
end

local function deal(s)
  if #s.stock == 0 then return false, nil end
  for i = 1, 10 do
    if #s.tab[i].up == 0 and #s.tab[i].down == 0 then
      return false, "Fill every column before dealing."
    end
  end
  for i = 1, 10 do
    s.tab[i].up[#s.tab[i].up + 1] = table.remove(s.stock)
  end
  for i = 1, 10 do collect(s, i) end
  s.moves = s.moves + 1
  return true
end

-- ---- Layout and drawing -------------------------------------------------------------------

local function bottom(h) return h - CH - 4 end

local function column_ys(s, i, h)
  local t = s.tab[i]
  local ddy, udy = 3, 11
  local room = bottom(h) - 4 - TOP
  local n = #t.up
  local need = #t.down * ddy + math.max(0, n - 1) * udy + CH
  if need > room and n > 1 then
    udy = math.max(5, (room - CH - #t.down * ddy) // (n - 1))
  end
  local ys, y = {}, TOP + #t.down * ddy
  for k = 1, n do ys[k] = y y = y + udy end
  return ys, ddy
end

function M.draw(s, w, h)
  pda.fill_rect(0, 18, w, h - 18, pda.BG)
  for i = 1, 10 do
    local t = s.tab[i]
    local x = col_x(i)
    local ys, ddy = column_ys(s, i, h)
    if #t.down == 0 and #t.up == 0 then art.slot(x, TOP, CW, CH) end
    for k = 1, #t.down do art.back(x, TOP + (k - 1) * ddy, CW, CH) end
    for k = 1, #t.up do
      art.face(t.up[k], x, ys[k], CW, CH, s.sel and s.sel.i == i and k >= s.sel.k)
    end
  end
  -- finished runs at the bottom left, the stock's deals at the bottom right
  local by = bottom(h)
  for k = 1, #s.done do art.face(s.done[k], 2 + (k - 1) * 8, by, CW, CH) end
  local deals = #s.stock // 10
  for k = 1, deals do art.back(w - CW - 2 - (deals - k) * 6, by, CW, CH) end
  if deals == 0 then art.slot(w - CW - 2, by, CW, CH) end
end

M.first = 2 -- the keys begin at a column, not at the stock, whose deal is a move

-- what the keys can reach: in each column the cards that can move, or the empty column; the stock
function M.places(s, w, h)
  local out = {}
  for i = 1, 10 do
    local up, ys = s.tab[i].up, column_ys(s, i, h)
    if #up == 0 then out[#out + 1] = {col_x(i), TOP, CW, CH} end
    for k = 1, #up do
      if run_from(up, k) then
        out[#out + 1] = {col_x(i), ys[k], CW, k < #up and ys[k + 1] - ys[k] or CH}
      end
    end
  end
  table.insert(out, 1, {w - CW - 2, bottom(h), CW, CH})
  return out
end

local function hit(s, x, y, h)
  if y >= bottom(h) and x >= 120 then return "stock" end
  local i = (x - 1) // STEP + 1
  if i < 1 or i > 10 or y < TOP or y >= bottom(h) then return nil end
  local ys = column_ys(s, i, h)
  for k = #ys, 1, -1 do
    if y >= ys[k] then
      if y > ys[#ys] + CH then return "col", i, nil end
      return "col", i, k
    end
  end
  return "col", i, nil
end

-- returns changed, message
function M.tap(s, x, y, w, h)
  local what, i, k = hit(s, x, y, h)
  local sel = s.sel
  if what == "stock" then
    s.sel = nil
    return deal(s)
  end
  if what ~= "col" then s.sel = nil return false end
  if sel then
    s.sel = nil
    if i == sel.i and k == sel.k then return auto(s, sel) end
    return move(s, sel, i)
  end
  if k and run_from(s.tab[i].up, k) then
    s.sel = {i = i, k = k}
  end
  return false
end

function M.status(s)
  return string.format("Game %d   %d move%s", s.game, s.moves, s.moves == 1 and "" or "s")
end

function M.can_finish() return false end

return M
