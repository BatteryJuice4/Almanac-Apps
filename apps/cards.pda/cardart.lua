-- cardart.lua: our own card faces and backs, drawn at any size. A card is a number from
-- 0 to 51: suit = card // 13 (0 spades, 1 hearts, 2 diamonds, 3 clubs), rank = card % 13
-- + 1 (1 ace ... 13 king). Red suits are red and filled in color, hollow in mono, so the
-- two colours stay apart on a black-and-white screen.
local M = {}

-- 7 x 7 suit signs, one byte a row, most significant bit first
local SOLID = {
  [0] = "\x10\x38\x7C\xFE\xFE\x10\x38", -- spade
  [1] = "\x6C\xFE\xFE\xFE\x7C\x38\x10", -- heart
  [2] = "\x10\x38\x7C\xFE\x7C\x38\x10", -- diamond
  [3] = "\x38\x38\xD6\xFE\xD6\x10\x38", -- club
}
local HOLLOW = {
  [1] = "\x6C\x92\x82\x82\x44\x28\x10",
  [2] = "\x10\x28\x44\x82\x44\x28\x10",
}
local RANKS = {"A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"}

function M.suit(c) return c // 13 end
function M.rank(c) return c % 13 + 1 end
function M.red(c) local s = c // 13 return s == 1 or s == 2 end

local function color_of(c)
  return M.red(c) and pda.color_mode() and pda.RED or pda.TEXT
end

function M.suit_sign(s, x, y, color_card)
  local bits = SOLID[s]
  local red = s == 1 or s == 2
  if red and not pda.color_mode() then bits = HOLLOW[s] end
  pda.bitmap(x, y, 7, 7, bits, red and pda.color_mode() and pda.RED or pda.TEXT)
end

-- a face-up card; `sel` draws its top strip reversed (chosen)
function M.face(c, x, y, w, h, sel)
  pda.fill_round_rect(x, y, w, h, 2, pda.BG)
  pda.round_rect(x, y, w, h, 2, pda.TEXT)
  local r = RANKS[M.rank(c)]
  local font = w >= 28 and "bold" or "small"
  local col = color_of(c)
  if sel then
    pda.fill_rect(x + 1, y + 1, w - 2, 11, pda.SELECT_BG)
    col = pda.SELECT_TEXT
  end
  local tx = pda.text(x + 2, y + 1, r, font, col)
  if sel then
    pda.bitmap(math.min(tx + 1, x + w - 9), y + 3, 7, 7,
               (M.red(c) and not pda.color_mode()) and HOLLOW[M.suit(c)] or SOLID[M.suit(c)],
               pda.SELECT_TEXT)
  else
    M.suit_sign(M.suit(c), math.min(tx + 1, x + w - 9), y + 3)
  end
  if h >= 30 then -- a bigger sign in the middle when there is room
    local cx, cy = x + w // 2 - 7, y + h // 2 - 2
    local bits = SOLID[M.suit(c)]
    if M.red(c) and not pda.color_mode() then bits = HOLLOW[M.suit(c)] end
    local mono = M.red(c) and pda.color_mode() and pda.RED or pda.TEXT
    for row = 0, 6 do
      local b = bits:byte(row + 1)
      for k = 0, 6 do
        if b & (0x80 >> k) ~= 0 then
          pda.fill_rect(cx + k * 2, cy + row * 2, 2, 2, mono)
        end
      end
    end
  end
end

-- a face-down card: a frame and a diagonal pattern
function M.back(x, y, w, h)
  pda.fill_round_rect(x, y, w, h, 2, pda.BG)
  pda.round_rect(x, y, w, h, 2, pda.TEXT)
  local col = pda.color_mode() and pda.BLUE or pda.TEXT
  for py = y + 2, y + h - 3 do
    for px = x + 2 + ((py - y) % 4), x + w - 3, 4 do
      pda.pixel(px, py, col)
    end
  end
end

-- an empty place (a dotted frame), with an optional letter
function M.slot(x, y, w, h, label)
  for px = x, x + w - 1, 2 do
    pda.pixel(px, y, pda.FRAME)
    pda.pixel(px, y + h - 1, pda.FRAME)
  end
  for py = y, y + h - 1, 2 do
    pda.pixel(x, py, pda.FRAME)
    pda.pixel(x + w - 1, py, pda.FRAME)
  end
  if label then
    pda.text(x + (w - pda.text_width(label, "small")) // 2, y + h // 2 - 4, label, "small",
             pda.FRAME)
  end
end

return M
