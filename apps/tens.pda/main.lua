-- Tens: an original number puzzle. Drag the stylus through neighbouring cells (up, down,
-- left, right) whose digits add up to exactly ten; they clear and the cells above fall.
-- A path of n cells scores n x n, so long paths pay; clearing the whole board doubles the
-- score. The game ends when no ten is left. Every deal has a number.
--
-- Files in the app's folder: game (the game in progress), best (the best score).

local app = {}

local COLS, ROWS = 6, 7
local CW, CH, X0, Y0 = 38, 30, 6, 22
local M_NEW, M_UNDO, M_AGAIN, M_NUMBER, M_HINT, M_HELP, M_ABOUT = 1, 2, 3, 4, 5, 6, 7

local g = nil        -- {number, score, cleared, grid = {[col] = {[row] = digit|0}}}
local path = {}      -- cells being dragged through: {c, r}
local hint = nil     -- a path shown by Hint
local undo = nil
local best = 0
local gained = 0     -- points from the last ten, shown until the next drag

-- ---- Deals ------------------------------------------------------------------------------------

local function rng(seed)
  local x = (seed * 2654435761 + 7) & 0xFFFFFFFF
  if x == 0 then x = 1 end
  return function(n)
    x = x ~ ((x << 13) & 0xFFFFFFFF)
    x = x ~ (x >> 17)
    x = x ~ ((x << 5) & 0xFFFFFFFF)
    return x % n + 1
  end
end

-- small digits come up more often, so tens of three or more cells are common
local BAG = {1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9}

local function deal(number)
  local r = rng(number)
  local grid = {}
  for c = 1, COLS do
    grid[c] = {}
    for row = 1, ROWS do grid[c][row] = BAG[r(#BAG)] end
  end
  return {number = number, score = 0, cleared = 0, grid = grid}
end

local function copy_game(x)
  local o = {number = x.number, score = x.score, cleared = x.cleared, grid = {}}
  for c = 1, COLS do
    o.grid[c] = {}
    for row = 1, ROWS do o.grid[c][row] = x.grid[c][row] end
  end
  return o
end

-- ---- Files ------------------------------------------------------------------------------------

local function save()
  if not g then return end
  local rows = {}
  for row = 1, ROWS do
    local t = {}
    for c = 1, COLS do t[c] = tostring(g.grid[c][row]) end
    rows[row] = table.concat(t)
  end
  pda.write("game", string.format("%d %d %d\n%s\n", g.number, g.score, g.cleared,
                                  table.concat(rows, "\n")))
end

local function load()
  local s = pda.read("game")
  if not s then return nil end
  local n, sc, cl = s:match("^(%d+) (%d+) (%d+)\n")
  if not n then return nil end
  local x = {number = tonumber(n), score = tonumber(sc), cleared = tonumber(cl), grid = {}}
  for c = 1, COLS do x.grid[c] = {} end
  local row = 0
  for line in s:gmatch("\n(%d+)") do
    row = row + 1
    if row > ROWS or #line ~= COLS then return nil end
    for c = 1, COLS do x.grid[c][row] = tonumber(line:sub(c, c)) end
  end
  return row == ROWS and x or nil
end

-- ---- Rules ------------------------------------------------------------------------------------

local function sum_of(p)
  local s = 0
  for _, cell in ipairs(p) do s = s + g.grid[cell[1]][cell[2]] end
  return s
end

local function in_path(p, c, r)
  for i, cell in ipairs(p) do
    if cell[1] == c and cell[2] == r then return i end
  end
  return nil
end

-- any path adding up to ten, or nil (a depth-first search; digits are at least 1, so a
-- path has at most ten cells)
local function find_ten()
  local p = {}
  local function walk(c, r, s)
    p[#p + 1] = {c, r}
    if s == 10 and #p >= 2 then return true end
    for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do
      local nc, nr = c + d[1], r + d[2]
      if nc >= 1 and nc <= COLS and nr >= 1 and nr <= ROWS then
        local v = g.grid[nc][nr]
        if v > 0 and s + v <= 10 and not in_path(p, nc, nr) then
          if walk(nc, nr, s + v) then return true end
        end
      end
    end
    p[#p] = nil
    return false
  end
  for c = 1, COLS do
    for r = 1, ROWS do
      local v = g.grid[c][r]
      if v > 0 and walk(c, r, v) then return p end
    end
  end
  return nil
end

local function empty()
  for c = 1, COLS do
    for r = 1, ROWS do if g.grid[c][r] > 0 then return false end end
  end
  return true
end

-- clears a path and lets the cells above fall; returns the points
local function clear(p)
  for _, cell in ipairs(p) do g.grid[cell[1]][cell[2]] = 0 end
  for c = 1, COLS do
    local col, out = g.grid[c], {}
    for r = ROWS, 1, -1 do
      if col[r] > 0 then out[#out + 1] = col[r] end
    end
    for r = ROWS, 1, -1 do col[r] = out[ROWS - r + 1] or 0 end
  end
  local pts = #p * #p
  g.score = g.score + pts
  g.cleared = g.cleared + #p
  return pts
end

-- ---- Drawing ----------------------------------------------------------------------------------

local function cell_rect(c, r) return X0 + (c - 1) * CW, Y0 + (r - 1) * CH end

local function draw_cell(c, r)
  local x, y = cell_rect(c, r)
  local v = g.grid[c][r]
  local on = in_path(path, c, r) or (hint and in_path(hint, c, r))
  pda.fill_rect(x, y, CW, CH, pda.BG)
  if v == 0 then return end
  local bg, fg = pda.BG, pda.TEXT
  if on then bg, fg = pda.SELECT_BG, pda.SELECT_TEXT end
  pda.fill_round_rect(x + 2, y + 2, CW - 4, CH - 4, 3, bg)
  pda.round_rect(x + 2, y + 2, CW - 4, CH - 4, 3, pda.FRAME)
  local t = tostring(v)
  local col = fg
  if not on and pda.color_mode() then
    col = ({pda.BLUE, pda.GREEN, pda.RED, pda.MAGENTA, pda.BLUE, pda.GREEN, pda.RED,
            pda.MAGENTA, pda.BLACK})[v]
  end
  pda.text(x + (CW - pda.text_width(t, "large")) // 2, y + 7, t, "large", col)
end

local function draw_status()
  local s
  if #path > 0 then
    s = string.format("Sum %d", sum_of(path))
  else
    s = string.format("%sScore %d   Best %d", gained > 0 and ("+" .. gained .. "   ") or "",
                      g.score, math.max(best, g.score))
  end
  pda.fill_rect(70, 0, 170, 15, pda.BG)
  pda.text(238 - pda.text_width(s, "small"), 4, s, "small")
end

function app.draw()
  if not g then return end
  pda.fill_rect(0, 18, 240, 222, pda.BG)
  for c = 1, COLS do
    for r = 1, ROWS do draw_cell(c, r) end
  end
  draw_status()
  if pda.key_spots then -- worked with keys: OK starts a path, the arrows take it on, OK ends it
    pda.key_spots{{X0, Y0, COLS * CW, ROWS * CH, cols = COLS, rows = ROWS}}
  end
end

-- ---- Playing ----------------------------------------------------------------------------------

local game_over

local function new_game(number)
  g = deal(number or math.random(100000))
  path, hint, undo, gained = {}, nil, nil, 0
  save()
  app.draw()
  if not find_ten() then game_over() end -- a deal with no ten at all ends at once
end

function game_over()
  local all = empty()
  if all then g.score = g.score * 2 end
  if g.score > best then
    best = g.score
    pda.write("best", tostring(best) .. "\n")
  end
  pda.delete("game")
  app.draw()
  local msg = string.format("%sGame %d: %d points, %d cells. Best %d.",
                            all and "Board cleared: score doubled! " or "No tens left. ",
                            g.number, g.score, g.cleared, best)
  g.over = true
  if pda.alert(all and "Cleared" or "Game Over", msg, "New Game|Not Now", "info") == 1 then
    new_game()
  end
end

local function cell_at(x, y)
  local c = (x - X0) // CW + 1
  local r = (y - Y0) // CH + 1
  if x < X0 or y < Y0 or c < 1 or c > COLS or r < 1 or r > ROWS then return nil end
  if g.grid[c][r] == 0 then return nil end
  return c, r
end

local function redraw_path(old)
  for _, cell in ipairs(old) do draw_cell(cell[1], cell[2]) end
  for _, cell in ipairs(path) do draw_cell(cell[1], cell[2]) end
  draw_status()
end

local ending = false  -- the OK that ends a path, on a device worked with keys

function app.pen_down(x, y)
  if not g or g.over then return end
  if pda.key_spot and pda.key_spot() then
    ending = #path > 0
    if ending then return end
  end
  local c, r = cell_at(x, y)
  local old = path
  if hint then
    old = {}
    for _, cell in ipairs(hint) do old[#old + 1] = cell end
    hint = nil
  end
  path = c and {{c, r}} or {}
  gained = 0
  redraw_path(old)
end

function app.pen_move(x, y)
  if not g or #path == 0 then return end
  local c, r = cell_at(x, y)
  if not c then return end
  local last = path[#path]
  if c == last[1] and r == last[2] then return end
  local old = {}
  for _, cell in ipairs(path) do old[#old + 1] = cell end
  local i = in_path(path, c, r)
  if i then
    for k = #path, i + 1, -1 do path[k] = nil end -- back over the path: shorten it
  elseif math.abs(c - last[1]) + math.abs(r - last[2]) == 1 then
    path[#path + 1] = {c, r}
  else
    return
  end
  redraw_path(old)
end

-- the keys' frame moved to another cell, or away to a menu
function app.spot(place, cell)
  if not place then ending = true return app.pen_up() end
  local c, r = (cell - 1) % COLS + 1, (cell - 1) // COLS + 1
  local x, y = cell_rect(c, r)
  app.pen_move(x + CW // 2, y + CH // 2)
end

function app.pen_up()
  if not g or #path == 0 then return end
  if pda.key_spot and pda.key_spot() and not ending then return end
  ending = false
  local p = path
  path = {}
  if #p >= 2 and sum_of(p) == 10 then
    undo = copy_game(g)
    gained = clear(p)
    save()
    app.draw()
    if not find_ten() then game_over() end
  else
    redraw_path(p)
  end
end

-- ---- Events -----------------------------------------------------------------------------------

function app.start()
  pda.title("Tens")
  pda.menu{
    {"Game", {M_NEW, "New Game", "N"}, {M_UNDO, "Undo", "U"}, {M_AGAIN, "Deal Again"},
     {M_NUMBER, "Choose Game Number..."}},
    {"Options", {M_HINT, "Hint", "H"}, {M_HELP, "How to Play"}, {M_ABOUT, "About Tens"}},
  }
  if pda.API_REVISION < 13 then
    pda.label{id = 1, x = 8, y = 40, w = 224, h = 60, style = "wrap",
              text = "Tens needs a newer system (pda.h revision 13)."}
    return
  end
  best = tonumber((pda.read("best") or ""):match("%d+") or "0")
  g = load()
  if g and find_ten() then app.draw() else new_game() end
end

function app.stop()
  if g and not g.over then save() end
end

function app.menu(id)
  if id == M_NEW then
    new_game()
  elseif id == M_AGAIN then
    new_game(g.number)
  elseif id == M_NUMBER then
    local n = pda.prompt_number("Choose Game", "Game number:", g.number, 1, 100000)
    if n then new_game(n) end
  elseif id == M_UNDO then
    if undo and not g.over then
      g, undo, gained = undo, nil, 0
      save()
      app.draw()
    else
      pda.status("Nothing to undo")
    end
  elseif id == M_HINT then
    if g.over then return end
    hint = find_ten()
    app.draw()
  elseif id == M_HELP then
    pda.alert("How to Play", (pda.key_spot and pda.key_spot() and "Press OK, go through " or "Drag through ") ..
              "neighbouring numbers that add up to 10" ..
              (pda.key_spot and pda.key_spot() and ", and press OK again. " or ". ") ..
              "They clear and the numbers above fall. A path of n cells scores n x n; " ..
              "clear the whole board to double your score.")
  elseif id == M_ABOUT then
    pda.alert("About Tens", "An original number puzzle for Almanac. Every deal has a " ..
              "number, so a good one can be played again. Version 1.0.")
  end
end

return app
