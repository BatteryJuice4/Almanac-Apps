-- freecell.lua: every card face up in eight columns, four free cells that hold one card
-- each, four foundations built up by suit from the ace. Columns build down in alternating
-- colours; a run moves together when there are enough free cells and empty columns to
-- move it a card at a time. Our own numbered deals (deck.lua), not anyone else's.
--
-- state.sel is the choice: {from = "cell"|"found"|"tab", i = place, k = card}.
local art = require("cardart")
local deck = require("deck")
local M = {}

M.name = "FreeCell"
local CW, CH, STEP = 28, 38, 29
local TOP, TAB_Y = 20, 62

local function col_x(i) return 3 + (i - 1) * STEP end

function M.new(game)
  local cards = {}
  for c = 0, 51 do cards[#cards + 1] = c end
  deck.shuffled(game, cards)
  local s = {game = game, moves = 0, cell = {false, false, false, false},
             found = {{}, {}, {}, {}}, tab = {}}
  for i = 1, 8 do s.tab[i] = {} end
  for n = 1, 52 do table.insert(s.tab[(n - 1) % 8 + 1], cards[n]) end
  return s
end

local function top(t) return t[#t] end

function M.won(s)
  return #s.found[1] + #s.found[2] + #s.found[3] + #s.found[4] == 52
end

local function fits_found(f, c)
  local t = top(f)
  if not t then return art.rank(c) == 1 end
  return art.suit(t) == art.suit(c) and art.rank(c) == art.rank(t) + 1
end

local function follows(lower, upper) -- `upper` may go on `lower`
  return art.red(lower) ~= art.red(upper) and art.rank(upper) == art.rank(lower) - 1
end

-- whether col[k..] is a run that may move as one
local function run_from(col, k)
  for j = k + 1, #col do
    if not follows(col[j - 1], col[j]) then return false end
  end
  return true
end

-- how many cards may move at once, one at a time through free cells and empty columns
local function most(s, to_empty)
  local free, empty = 0, 0
  for i = 1, 4 do if not s.cell[i] then free = free + 1 end end
  for i = 1, 8 do if #s.tab[i] == 0 then empty = empty + 1 end end
  if to_empty then empty = empty - 1 end
  return (free + 1) * (1 << math.max(0, empty))
end

local function picked(s, sel)
  if sel.from == "cell" then return {s.cell[sel.i]} end
  if sel.from == "found" then return {top(s.found[sel.i])} end
  local out = {}
  for k = sel.k, #s.tab[sel.i] do out[#out + 1] = s.tab[sel.i][k] end
  return out
end

local function take(s, sel)
  if sel.from == "cell" then s.cell[sel.i] = false
  elseif sel.from == "found" then table.remove(s.found[sel.i])
  else
    local t = s.tab[sel.i]
    for _ = sel.k, #t do table.remove(t) end
  end
end

-- returns true if it moved
local function move(s, sel, to, i)
  local cards = picked(s, sel)
  if #cards == 0 or not cards[1] then return false end
  if sel.from == to and sel.i == i then return false end
  if to == "found" then
    if #cards ~= 1 or not fits_found(s.found[i], cards[1]) then return false end
    take(s, sel)
    table.insert(s.found[i], cards[1])
  elseif to == "cell" then
    if #cards ~= 1 or s.cell[i] then return false end
    take(s, sel)
    s.cell[i] = cards[1]
  else
    local t = s.tab[i]
    local tp = top(t)
    if tp and not follows(tp, cards[1]) then return false end
    if #cards > most(s, not tp) then return false, "Not enough free cells to move them all." end
    take(s, sel)
    for _, c in ipairs(cards) do table.insert(t, c) end
  end
  s.moves = s.moves + 1
  return true
end

-- a chosen card tapped again: home, else onto a column, else a free cell
local function auto(s, sel)
  local cards = picked(s, sel)
  if #cards == 1 then
    for i = 1, 4 do if move(s, sel, "found", i) then return true end end
  end
  local msg
  for pass = 1, 2 do -- columns with cards first, then empty ones
    for i = 1, 8 do
      if (pass == 1) == (#s.tab[i] > 0) then
        local ok, m = move(s, sel, "tab", i)
        if ok then return true end
        msg = msg or m
      end
    end
  end
  if #cards == 1 and sel.from == "tab" then
    for i = 1, 4 do if move(s, sel, "cell", i) then return true end end
  end
  return false, msg
end

-- once every column runs downward, nothing is in the way: the rest goes home
function M.can_finish(s)
  if M.won(s) then return false end
  for i = 1, 8 do
    local t = s.tab[i]
    for k = 2, #t do
      if art.rank(t[k]) > art.rank(t[k - 1]) then return false end
    end
  end
  return true
end

function M.finish(s)
  local moved = true
  while moved do
    moved = false
    for i = 1, 12 do
      local c = i <= 8 and top(s.tab[i]) or s.cell[i - 8]
      if c then
        for f = 1, 4 do
          if fits_found(s.found[f], c) then
            if i <= 8 then table.remove(s.tab[i]) else s.cell[i - 8] = false end
            table.insert(s.found[f], c)
            s.moves = s.moves + 1
            moved = true
            break
          end
        end
      end
    end
  end
end

-- ---- Layout and drawing -------------------------------------------------------------------

local function column_ys(s, i, h)
  local n = #s.tab[i]
  local dy = 13
  local room = h - TAB_Y - 2
  if n > 1 and (n - 1) * dy + CH > room then dy = math.max(6, (room - CH) // (n - 1)) end
  local ys = {}
  for k = 1, n do ys[k] = TAB_Y + (k - 1) * dy end
  return ys
end

function M.draw(s, w, h)
  pda.fill_rect(0, 18, w, h - 18, pda.BG)
  for i = 1, 4 do
    local x = col_x(i)
    if s.cell[i] then
      art.face(s.cell[i], x, TOP, CW, CH, s.sel and s.sel.from == "cell" and s.sel.i == i)
    else
      art.slot(x, TOP, CW, CH)
    end
    local f = s.found[i]
    x = col_x(4 + i)
    if #f > 0 then
      art.face(top(f), x, TOP, CW, CH, s.sel and s.sel.from == "found" and s.sel.i == i)
    else
      art.slot(x, TOP, CW, CH, "A")
    end
  end
  for i = 1, 8 do
    local t = s.tab[i]
    local x = col_x(i)
    local ys = column_ys(s, i, h)
    if #t == 0 then art.slot(x, TAB_Y, CW, CH) end
    for k = 1, #t do
      art.face(t[k], x, ys[k], CW, CH, s.sel and s.sel.from == "tab" and s.sel.i == i and k >= s.sel.k)
    end
  end
end

-- what the keys can reach: the cells, the foundations, and in each column the cards that can move
function M.places(s, w, h)
  local out = {}
  for i = 1, 8 do out[i] = {col_x(i), TOP, CW, CH} end
  for i = 1, 8 do
    local t, ys = s.tab[i], column_ys(s, i, h)
    if #t == 0 then out[#out + 1] = {col_x(i), TAB_Y, CW, CH} end
    for k = 1, #t do
      if run_from(t, k) then
        out[#out + 1] = {col_x(i), ys[k], CW, k < #t and ys[k + 1] - ys[k] or CH}
      end
    end
  end
  return out
end

local function hit(s, x, y, h)
  local col = (x - 3) // STEP + 1
  if col < 1 or col > 8 then return nil end
  if y >= TOP and y < TOP + CH then
    if col <= 4 then return "cell", col end
    return "found", col - 4
  end
  if y >= TAB_Y then
    local ys = column_ys(s, col, h)
    local k
    for j = #ys, 1, -1 do
      if y >= ys[j] then k = j break end
    end
    if k and y > ys[#ys] + CH then k = nil end
    return "tab", col, k
  end
end

function M.tap(s, x, y, w, h)
  local what, i, k = hit(s, x, y, h)
  local sel = s.sel
  if sel then
    s.sel = nil
    local same = what == sel.from and i == sel.i and (what ~= "tab" or k == sel.k)
    if same then return auto(s, sel) end
    if what then return move(s, sel, what, i) end
    return false
  end
  if what == "cell" and s.cell[i] then
    s.sel = {from = "cell", i = i}
  elseif what == "found" and #s.found[i] > 0 then
    s.sel = {from = "found", i = i}
  elseif what == "tab" and k then
    if run_from(s.tab[i], k) then
      s.sel = {from = "tab", i = i, k = k}
    else
      return false, "Only a run in alternating colours moves together."
    end
  end
  return false
end

function M.status(s)
  return string.format("Game %d   %d move%s", s.game, s.moves, s.moves == 1 and "" or "s")
end

return M
