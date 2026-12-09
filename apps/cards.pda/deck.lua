-- deck.lua: numbered deals. A game number seeds a small generator (xorshift32), so the
-- same number always deals the same cards, here and on any other Almanac.
local M = {}

function M.rng(seed)
  local x = (seed * 2654435761 + 1) & 0xFFFFFFFF
  if x == 0 then x = 1 end
  return function(n) -- 1..n
    x = x ~ ((x << 13) & 0xFFFFFFFF)
    x = x ~ (x >> 17)
    x = x ~ ((x << 5) & 0xFFFFFFFF)
    return x % n + 1
  end
end

-- cards (0..51 each) for `decks` decks, shuffled by game number
function M.shuffled(game, cards)
  local r = M.rng(game)
  for i = #cards, 2, -1 do
    local j = r(i)
    cards[i], cards[j] = cards[j], cards[i]
  end
  return cards
end

function M.copy(t)
  if type(t) ~= "table" then return t end
  local o = {}
  for k, v in pairs(t) do o[k] = M.copy(v) end
  return o
end

-- a game's state as text and back: nested tables of numbers, strings and booleans
function M.save(t)
  local parts = {}
  local function put(v)
    local ty = type(v)
    if ty == "table" then
      parts[#parts + 1] = "{"
      local n = #v
      for i = 1, n do put(v[i]) parts[#parts + 1] = "," end
      for k, x in pairs(v) do
        if type(k) == "string" then
          parts[#parts + 1] = k .. "="
          put(x)
          parts[#parts + 1] = ","
        end
      end
      parts[#parts + 1] = "}"
    elseif ty == "number" then
      parts[#parts + 1] = tostring(math.tointeger(v) or v)
    elseif ty == "boolean" then
      parts[#parts + 1] = v and "true" or "false"
    else
      parts[#parts + 1] = string.format("%q", tostring(v))
    end
  end
  put(t)
  return table.concat(parts)
end

-- reads only what save() writes (no code is run)
function M.load(s)
  local pos = 1
  local function ws() pos = s:find("[^%s]", pos) or #s + 1 end
  local value
  function value()
    ws()
    local c = s:sub(pos, pos)
    if c == "{" then
      pos = pos + 1
      local t = {}
      while true do
        ws()
        if s:sub(pos, pos) == "}" then pos = pos + 1 return t end
        local key = s:match("^([%a_][%w_]*)=", pos)
        if key and key ~= "true" and key ~= "false" then
          pos = pos + #key + 1
          t[key] = value()
        else
          t[#t + 1] = value()
        end
        ws()
        if s:sub(pos, pos) == "," then pos = pos + 1 end
      end
    elseif c == '"' then
      local e = pos + 1
      while true do
        local q = s:find('"', e, true)
        if not q then error("bad save") end
        local bs = 0
        local k = q - 1
        while s:sub(k, k) == "\\" do bs = bs + 1 k = k - 1 end
        if bs % 2 == 0 then
          local str = s:sub(pos + 1, q - 1):gsub("\\(.)", "%1")
          pos = q + 1
          return str
        end
        e = q + 1
      end
    elseif s:sub(pos, pos + 3) == "true" then pos = pos + 4 return true
    elseif s:sub(pos, pos + 4) == "false" then pos = pos + 5 return false
    else
      local num = s:match("^%-?[%d%.e%+%-]+", pos)
      if not num then error("bad save") end
      pos = pos + #num
      return tonumber(num)
    end
  end
  local ok, v = pcall(value)
  return ok and v or nil
end

return M
