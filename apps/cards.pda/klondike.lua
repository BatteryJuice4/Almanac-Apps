-- klondike.lua: the classic patience game ("Solitaire"). Seven columns built down in
-- alternating colours, four foundations built up by suit from the ace, a stock turned one
-- or three cards at a time, as many passes as you like.
--
-- Play with the stylus: tap a card to choose it (and the cards on it), then tap where it
-- goes; tap a chosen card again to send it home (or anywhere it fits); tap the stock to
-- turn cards. state.sel is the choice: {from = "waste"|"found"|"tab", i = pile, k = card}.
local art = require("cardart")
local deck = require("deck")
local M = {}

M.name = "Solitaire"
local CW, CH = 32, 44
local TOP, TAB_Y = 20, 68

local function col_x(i) return 2 + (i - 1) * 34 end

function M.new(game, draw3)
  local cards = {}
  for c = 0, 51 do cards[#cards + 1] = c end
  deck.shuffled(game, cards)
  local s = {game = game, draw = draw3 and 3 or 1, moves = 0, stock = {}, waste = {},
             found = {{}, {}, {}, {}}, tab = {}}
  local n = 1
  for i = 1, 7 do
    local t = {down = {}, up = {}}
    for _ = 1, i - 1 do t.down[#t.down + 1] = cards[n] n = n + 1 end
    t.up[1] = cards[n] n = n + 1
    s.tab[i] = t
  end
  for k = n, 52 do s.stock[#s.stock + 1] = cards[k] end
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

local function fits_tab(t, c)
  local tp = top(t.up)
  if not tp then return #t.down == 0 and art.rank(c) == 13 end
  return art.red(tp) ~= art.red(c) and art.rank(c) == art.rank(tp) - 1
end

-- the cards a choice picks up
local function picked(s, sel)
  if sel.from == "waste" then return {top(s.waste)} end
  if sel.from == "found" then return {top(s.found[sel.i])} end
  local up = s.tab[sel.i].up
  local out = {}
  for k = sel.k, #up do out[#out + 1] = up[k] end
  return out
end

local function take(s, sel)
  if sel.from == "waste" then table.remove(s.waste)
  elseif sel.from == "found" then table.remove(s.found[sel.i])
  else
    local t = s.tab[sel.i]
    for _ = sel.k, #t.up do table.remove(t.up) end
    if #t.up == 0 and #t.down > 0 then t.up[1] = table.remove(t.down) end
  end
end

-- moves the choice to a place, if the rules allow: true if it moved
local function move(s, sel, to, i)
  local cards = picked(s, sel)
  if #cards == 0 then return false end
  if to == "found" then
    if #cards ~= 1 or not fits_found(s.found[i], cards[1]) then return false end
    if sel.from == "found" and sel.i == i then return false end
    take(s, sel)
    table.insert(s.found[i], cards[1])
  else
    if sel.from == "tab" and sel.i == i then return false end
    if not fits_tab(s.tab[i], cards[1]) then return false end
    take(s, sel)
    for _, c in ipairs(cards) do table.insert(s.tab[i].up, c) end
  end
  s.moves = s.moves + 1
  return true
end

-- sends the choice home, or else to the first column it fits
local function auto(s, sel)
  local cards = picked(s, sel)
  if #cards == 1 then
    for i = 1, 4 do
      if move(s, sel, "found", i) then return true end
    end
  end
  for i = 1, 7 do
    if move(s, sel, "tab", i) then return true end
  end
  return false
end

local function turn(s)
  if #s.stock == 0 then
    if #s.waste == 0 then return false end
    while #s.waste > 0 do s.stock[#s.stock + 1] = table.remove(s.waste) end
  else
    for _ = 1, s.draw do
      if #s.stock == 0 then break end
      s.waste[#s.waste + 1] = table.remove(s.stock)
    end
  end
  s.moves = s.moves + 1
  return true
end

-- when every card is face up and the stock is used, the rest goes home by itself
function M.can_finish(s)
  if #s.stock > 0 or #s.waste > 0 then return false end
  for i = 1, 7 do if #s.tab[i].down > 0 then return false end end
  return not M.won(s)
end

function M.finish(s)
  local moved = true
  while moved do
    moved = false
    for i = 1, 7 do
      local c = top(s.tab[i].up)
      if c then
        for f = 1, 4 do
          if fits_found(s.found[f], c) then
            table.remove(s.tab[i].up)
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

local function waste_shown(s)
  return s.draw == 3 and math.min(3, #s.waste) or math.min(1, #s.waste)
end

-- y of each face-up card in a column, squeezed to fit the screen
local function column_ys(s, i, h)
  local t = s.tab[i]
  local down_dy, up_dy = 4, 13
  local n_up = #t.up
  local need = #t.down * down_dy + math.max(0, n_up - 1) * up_dy + CH
  local room = h - TAB_Y - 2
  if need > room and n_up > 1 then
    up_dy = math.max(7, (room - CH - #t.down * down_dy) // (n_up - 1))
  end
  local ys = {}
  local y = TAB_Y + #t.down * down_dy
  for k = 1, n_up do ys[k] = y y = y + up_dy end
  return ys, down_dy
end

function M.draw(s, w, h)
  pda.fill_rect(0, 18, w, h - 18, pda.BG)
  -- stock and waste
  if #s.stock > 0 then art.back(col_x(1), TOP, CW, CH) else art.slot(col_x(1), TOP, CW, CH, "O") end
  local nshow = waste_shown(s)
  if nshow == 0 then art.slot(col_x(2), TOP, CW, CH) end
  for k = 1, nshow do
    local c = s.waste[#s.waste - nshow + k]
    local sel = s.sel and s.sel.from == "waste" and k == nshow
    art.face(c, col_x(2) + (k - 1) * 8, TOP, CW, CH, sel)
  end
  -- foundations
  for i = 1, 4 do
    local f = s.found[i]
    local x = col_x(3 + i)
    if #f > 0 then
      art.face(top(f), x, TOP, CW, CH, s.sel and s.sel.from == "found" and s.sel.i == i)
    else
      art.slot(x, TOP, CW, CH, "A")
    end
  end
  -- columns
  for i = 1, 7 do
    local t = s.tab[i]
    local x = col_x(i)
    local ys, ddy = column_ys(s, i, h)
    if #t.down == 0 and #t.up == 0 then art.slot(x, TAB_Y, CW, CH, "K") end
    for k = 1, #t.down do art.back(x, TAB_Y + (k - 1) * ddy, CW, CH) end
    for k = 1, #t.up do
      local sel = s.sel and s.sel.from == "tab" and s.sel.i == i and k >= s.sel.k
      art.face(t.up[k], x, ys[k], CW, CH, sel)
    end
  end
end

-- what the keys can reach: the stock, the waste's top card, the foundations, each card face up
-- (as much of it as shows) and empty columns
function M.places(s, w, h)
  local out = {{col_x(1), TOP, CW, CH}}
  local nshow = waste_shown(s)
  if nshow > 0 then out[2] = {col_x(2) + (nshow - 1) * 8, TOP, CW, CH} end
  for i = 1, 4 do out[#out + 1] = {col_x(3 + i), TOP, CW, CH} end
  for i = 1, 7 do
    local ys = column_ys(s, i, h)
    if #ys == 0 then out[#out + 1] = {col_x(i), TAB_Y, CW, CH} end
    for k = 1, #ys do
      out[#out + 1] = {col_x(i), ys[k], CW, k < #ys and ys[k + 1] - ys[k] or CH}
    end
  end
  return out
end

-- ---- Taps ---------------------------------------------------------------------------------------

local function hit(s, x, y, h)
  if y >= TOP and y < TOP + CH then
    local col = (x - 2) // 34 + 1
    if col == 1 then return "stock" end
    if col == 2 or (col == 3 and s.draw == 3) then return "waste" end
    if col >= 4 and col <= 7 then return "found", col - 3 end
    return nil
  end
  if y >= TAB_Y then
    local i = (x - 2) // 34 + 1
    if i < 1 or i > 7 then return nil end
    local ys = column_ys(s, i, h)
    local k = nil
    for j = #ys, 1, -1 do
      if y >= ys[j] then k = j break end
    end
    if k and y > ys[#ys] + CH then k = nil end
    return "tab", i, k
  end
end

-- a tap at (x, y): returns true when the game changed (for undo and saving)
function M.tap(s, x, y, w, h)
  local what, i, k = hit(s, x, y, h)
  local sel = s.sel
  if what == "stock" then
    s.sel = nil
    return turn(s)
  end
  if sel then
    -- the same card again: send it home or wherever it fits
    local same = (what == sel.from and (what == "waste" or i == sel.i) and
                  (what ~= "tab" or k == sel.k))
    s.sel = nil
    if same then return auto(s, sel) end
    if what == "found" then return move(s, sel, "found", i) end
    if what == "tab" then return move(s, sel, "tab", i) end
    return false
  end
  if what == "waste" and #s.waste > 0 then
    s.sel = {from = "waste"}
  elseif what == "found" and #s.found[i] > 0 then
    s.sel = {from = "found", i = i}
  elseif what == "tab" and k then
    s.sel = {from = "tab", i = i, k = k}
  end
  return false
end

function M.status(s)
  return string.format("Game %d   %d move%s", s.game, s.moves, s.moves == 1 and "" or "s")
end

return M
