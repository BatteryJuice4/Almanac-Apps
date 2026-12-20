-- Passwords (Password Keeper): user names, passwords, web sites and notes in one vault,
-- encrypted with a master password (pda.h revision 21: PBKDF2 and AES-256-GCM).
--
-- The vault is one file, vault.bin, in the app's folder (PDA/appdata/passwords/):
--   ALMANAC-VAULT 1 pbkdf2-sha256 <iterations> <salt in hex>\n
--   followed by pda.encrypt(key, body, <that first line>)
-- where key = PBKDF2(master password, salt, iterations, 32 bytes), and the body is one
-- entry a line: title, user name, password, web site, notes, time changed, separated by
-- tabs, with \\, \t and \n escaped. The first line is the encryption's associated data,
-- so changing it (fewer iterations, say) makes the vault refuse to open. A wrong password
-- opens nothing; there is no other check and no way back without the password.
--
-- The key lives only while the app is open: leaving the app (or the device turning off)
-- locks the vault. A password put on the clipboard is taken off after a minute, or when
-- the app closes, if it is still there. The previous vault is kept as vault.bak.

local app = {}

local VAULT, BACKUP = "vault.bin", "vault.bak"
local MAGIC = "ALMANAC-VAULT 1 pbkdf2-sha256"
local ITERATIONS = 20000 -- measure on the device; kept in the file, so it can grow later
local CLIP_MS = 60000

-- menu commands
local M_NEW, M_DELETE, M_CHANGE, M_LOCK, M_ABOUT = 1, 2, 3, 4, 5
-- controls, by screen
local C_ICON, C_TEXT, C_PW, C_PW2, C_UNLOCK = 1, 2, 3, 4, 5
local C_SEARCH, C_LIST, C_NEW, C_LOCKB, C_COUNT = 10, 11, 12, 13, 14
local C_TITLE, C_USER_L, C_USER, C_USER_COPY, C_PASS_L, C_PASS, C_SHOW, C_PASS_COPY,
      C_URL_L, C_URL, C_NOTES_L, C_NOTES, C_DONE, C_EDIT = 20, 21, 22, 23, 24, 25, 26, 27,
      28, 29, 30, 31, 32, 33
local E_FIELDS = {title = 40, user = 41, pass = 42, url = 43, notes = 44}
local E_GEN, E_OK, E_CANCEL, E_DEL = 50, 51, 52, 53

local W, H = 240, 240
local key = nil       -- while unlocked
local header = nil    -- the vault's first line, with its newline
local entries = {}    -- {title, user, pass, url, notes, changed}
local shown = {}      -- indexes into entries, as the list shows them
local screen = "locked"
local current = nil   -- the entry viewed or edited (index), nil for a new one
local reveal = false
local clip_secret = nil

-- ---- The vault ---------------------------------------------------------------------------

local function esc(s)
  return (s:gsub("\\", "\\\\"):gsub("\t", "\\t"):gsub("\n", "\\n"))
end

local UNESC = {["\\"] = "\\", t = "\t", n = "\n"}
local function unesc(s)
  return (s:gsub("\\(.)", function(c) return UNESC[c] or c end))
end

local function encode()
  local lines = {}
  for _, e in ipairs(entries) do
    lines[#lines + 1] = table.concat({esc(e.title), esc(e.user), esc(e.pass), esc(e.url),
                                      esc(e.notes), tostring(e.changed or 0)}, "\t")
  end
  return table.concat(lines, "\n")
end

local function decode(body)
  local list = {}
  for line in body:gmatch("[^\n]+") do
    local f = {}
    for part in (line .. "\t"):gmatch("([^\t]*)\t") do
      f[#f + 1] = part
    end
    list[#list + 1] = {title = unesc(f[1] or ""), user = unesc(f[2] or ""),
                       pass = unesc(f[3] or ""), url = unesc(f[4] or ""),
                       notes = unesc(f[5] or ""), changed = tonumber(f[6]) or 0}
  end
  return list
end

local function new_header(iterations)
  return string.format("%s %d %s\n", MAGIC, iterations, pda.hex(pda.random_bytes(16)))
end

-- iterations and salt from a header line
local function params(h)
  local it, salt = h:match("^" .. MAGIC:gsub("%-", "%%-") .. " (%d+) (%x+)\n$")
  return tonumber(it), salt and pda.unhex(salt)
end

local function save()
  local old = pda.read(VAULT)
  if old then
    pda.write(BACKUP, old)
  end
  local ok, err = pda.write(VAULT, header .. pda.encrypt(key, encode(), header))
  if not ok then
    pda.alert("Passwords", "The vault could not be saved: " .. tostring(err), nil, "error")
  end
  return ok
end

local function derive(password, h)
  local it, salt = params(h)
  return pda.pbkdf2(password, salt, it)
end

-- ---- Clipboard -----------------------------------------------------------------------------

local function copy(text, what, secret)
  pda.clipboard(text)
  if secret then
    clip_secret = text
    pda.timer(CLIP_MS)
    pda.status(what .. " copied for a minute")
  else
    pda.status(what .. " copied")
  end
end

local function clear_clip()
  if clip_secret and pda.clipboard() == clip_secret then
    pda.clipboard("")
  end
  clip_secret = nil
end

function app.timer()
  clear_clip()
end

-- ---- Screens -------------------------------------------------------------------------------

local function sorted()
  table.sort(entries, function(a, b) return a.title:lower() < b.title:lower() end)
end

local function bottom_y()
  return H - 18
end

local show_list -- forward

-- after each pda.clear_controls(): systems before 2026-12-09 cleared the menus with it
local function set_menus()
  pda.menu{
    {"Record", {M_NEW, "New Entry", "N"}, {M_DELETE, "Delete Entry..."}},
    {"Options", {M_CHANGE, "Change Password..."}, {M_LOCK, "Lock", "L"},
     {M_ABOUT, "About Passwords"}},
  }
end

local function new_screen()
  pda.clear_controls()
  set_menus()
end

local function show_locked(first)
  screen = "locked"
  key, entries, current = nil, {}, nil
  new_screen()
  pda.title("Passwords")
  pda.icon{id = C_ICON, x = (W - 16) // 2, y = 34, icon = "lock"}
  if first then
    -- (a label holds 63 characters: two of them)
    pda.label{id = C_TEXT, x = 12, y = 52, w = W - 24, h = 32, style = "wrap",
              text = "Choose a password for the vault and type it twice."}
    pda.label{id = C_PW2 + 100, x = 12, y = 84, w = W - 24, h = 32, style = "wrap",
              text = "If it is forgotten, nothing in it can be recovered."}
    pda.field{id = C_PW, x = 30, y = 118, w = W - 60, password = true, style = "boxed", max = 63}
    pda.field{id = C_PW2, x = 30, y = 140, w = W - 60, password = true, style = "boxed", max = 63}
    pda.button{id = C_UNLOCK, x = (W - 60) // 2, y = 166, w = 60, text = "Create", style = "default"}
  else
    pda.label{id = C_TEXT, x = 12, y = 64, w = W - 24, text = "Type the vault's password.",
              align = "center"}
    pda.field{id = C_PW, x = 30, y = 90, w = W - 60, password = true, style = "boxed", max = 63}
    pda.button{id = C_UNLOCK, x = (W - 60) // 2, y = 116, w = 60, text = "Open", style = "default"}
  end
  pda.focus(C_PW)
  pda.draw_controls()
end

local function list_items(filter)
  shown = {}
  local items = {}
  local f = filter and filter:lower() or ""
  for i, e in ipairs(entries) do
    if f == "" or e.title:lower():find(f, 1, true) or e.user:lower():find(f, 1, true) or
       e.url:lower():find(f, 1, true) then
      shown[#shown + 1] = i
      items[#items + 1] = e.title .. "\t" .. e.user
    end
  end
  return items
end

local function count_text()
  local n = #entries
  return n == 1 and "1 entry" or string.format("%d entries", n)
end

function show_list(filter)
  screen = "list"
  current, reveal = nil, false
  new_screen()
  pda.title("Passwords")
  pda.field{id = C_SEARCH, x = 4, y = 20, w = W - 8, style = "search", max = 40, text = filter or ""}
  local items = list_items(filter)
  pda.list{id = C_LIST, x = 0, y = 38, w = W, h = bottom_y() - 42, items = items,
           style = "columns"}
  pda.row_menu(C_LIST, {"Copy Password", "Copy User Name", "Delete..."})
  pda.button{id = C_NEW, x = 4, y = bottom_y(), text = "New"}
  pda.button{id = C_LOCKB, x = 40, y = bottom_y(), text = "Lock"}
  pda.label{id = C_COUNT, x = 90, y = bottom_y() + 2, w = W - 94, text = count_text(),
            align = "right", font = "small"}
  if #entries == 0 then
    pda.label{id = C_TEXT, x = 12, y = 70, w = W - 24, h = 40, style = "wrap",
              text = "No entries yet. Choose New to add one."}
  end
  pda.draw_controls()
end

local function masked(e)
  return reveal and e.pass or string.rep("*", math.min(#e.pass, 16))
end

local function show_entry(i)
  screen = "entry"
  current = i
  local e = entries[i]
  new_screen()
  pda.title("Passwords")
  pda.label{id = C_TITLE, x = 4, y = 20, w = W - 8, text = e.title, style = "heading"}
  pda.label{id = C_USER_L, x = 6, y = 40, text = "User name", font = "small"}
  pda.label{id = C_USER, x = 10, y = 52, w = W - 64, text = e.user ~= "" and e.user or "-"}
  pda.button{id = C_USER_COPY, x = W - 46, y = 50, w = 40, text = "Copy"}
  pda.label{id = C_PASS_L, x = 6, y = 72, text = "Password", font = "small"}
  pda.label{id = C_PASS, x = 10, y = 84, w = W - 108, text = masked(e)}
  pda.button{id = C_SHOW, x = W - 92, y = 82, w = 42, text = reveal and "Hide" or "Show"}
  pda.button{id = C_PASS_COPY, x = W - 46, y = 82, w = 40, text = "Copy"}
  pda.label{id = C_URL_L, x = 6, y = 104, text = "Web site", font = "small"}
  pda.label{id = C_URL, x = 10, y = 116, w = W - 16, text = e.url ~= "" and e.url or "-"}
  pda.label{id = C_NOTES_L, x = 6, y = 136, text = "Notes", font = "small"}
  pda.field{id = C_NOTES, x = 6, y = 148, w = W - 12, h = bottom_y() - 152, multiline = true,
            style = "view", text = e.notes, max = 2000}
  pda.button{id = C_DONE, x = 4, y = bottom_y(), text = "Done"}
  pda.button{id = C_EDIT, x = 44, y = bottom_y(), text = "Edit"}
  pda.draw_controls()
end

local function show_edit(i)
  screen = "edit"
  current = i
  local e = i and entries[i] or {title = "", user = "", pass = "", url = "", notes = ""}
  new_screen()
  pda.title(i and "Edit Entry" or "New Entry")
  local function row(y, label, fid, value, w)
    pda.label{id = fid + 100, x = 4, y = y, text = label, font = "bold"}
    pda.field{id = fid, x = 78, y = y, w = w or (W - 82), text = value, max = 100}
  end
  row(24, "Title:", E_FIELDS.title, e.title)
  row(44, "User:", E_FIELDS.user, e.user)
  row(64, "Password:", E_FIELDS.pass, e.pass, W - 82 - 40)
  pda.button{id = E_GEN, x = W - 40, y = 62, w = 36, text = "New"}
  row(84, "Web site:", E_FIELDS.url, e.url)
  pda.label{id = E_FIELDS.notes + 100, x = 4, y = 104, text = "Notes:", font = "bold"}
  pda.field{id = E_FIELDS.notes, x = 4, y = 118, w = W - 8, h = bottom_y() - 124, multiline = true,
            style = "boxed", text = e.notes, max = 2000}
  pda.button{id = E_OK, x = 4, y = bottom_y(), text = "OK", style = "default"}
  pda.button{id = E_CANCEL, x = 40, y = bottom_y(), text = "Cancel"}
  if i then
    pda.button{id = E_DEL, x = 92, y = bottom_y(), text = "Delete..."}
  end
  pda.focus(E_FIELDS.title)
  pda.draw_controls()
end

-- ---- Actions --------------------------------------------------------------------------------

local GEN_CHARS = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!#$%&*+-=?@_"

-- A random password: letters, digits and symbols, with no look-alikes (0/O, 1/l/I).
local function generate(len)
  local n, out = #GEN_CHARS, {}
  local limit = 256 - 256 % n -- bytes at or over this are thrown away: no bias
  while #out < len do
    for b in pda.random_bytes(len * 2):gmatch(".") do
      local v = b:byte()
      if v < limit and #out < len then
        local k = v % n + 1
        out[#out + 1] = GEN_CHARS:sub(k, k)
      end
    end
  end
  return table.concat(out)
end

local function unlock()
  local pw = pda.get(C_PW) or ""
  if not pda.read(VAULT) then
    local pw2 = pda.get(C_PW2) or ""
    if #pw < 4 then
      pda.alert("Passwords", "Use at least 4 characters (longer is safer).", nil, "warning")
      return
    end
    if pw ~= pw2 then
      pda.alert("Passwords", "The two passwords are not the same.", nil, "warning")
      return
    end
    header = new_header(ITERATIONS)
    key = derive(pw, header)
    entries = {}
    if save() then show_list() end
    return
  end
  local data = pda.read(VAULT)
  local h = data:match("^([^\n]*\n)")
  if not h or not params(h) then
    pda.alert("Passwords", "This vault was made by a newer version of Passwords, or is damaged.",
              nil, "error")
    return
  end
  local k = derive(pw, h)
  local body = pda.decrypt(k, data:sub(#h + 1), h)
  if not body then
    pda.alert("Passwords", "That is not the vault's password.", nil, "warning")
    pda.set(C_PW, "")
    pda.focus(C_PW)
    return
  end
  key, header, entries = k, h, decode(body)
  sorted()
  show_list()
end

local function delete(i)
  local e = entries[i]
  if pda.alert("Delete Entry", "Delete \"" .. e.title .. "\"?", "Delete|Cancel", "confirm") == 1 then
    table.remove(entries, i)
    save()
    show_list(pda.get(C_SEARCH))
    return true
  end
  return false
end

local function commit_edit()
  local e = {}
  for name, id in pairs(E_FIELDS) do
    e[name] = pda.get(id) or ""
  end
  if e.title == "" then
    pda.alert("Passwords", "Give the entry a title.", nil, "warning")
    pda.focus(E_FIELDS.title)
    return
  end
  e.changed = pda.now()
  if current then
    entries[current] = e
  else
    entries[#entries + 1] = e
  end
  sorted()
  save()
  for i, x in ipairs(entries) do
    if x == e then
      show_entry(i)
      return
    end
  end
end

local function change_password()
  local old = pda.prompt("Change Password", "Current password:", "", "password", 63)
  if not old then return end
  if derive(old, header) ~= key then
    pda.alert("Passwords", "That is not the vault's password.", nil, "warning")
    return
  end
  local new = pda.prompt("Change Password", "New password:", "", "password", 63)
  if not new then return end
  if #new < 4 then
    pda.alert("Passwords", "Use at least 4 characters (longer is safer).", nil, "warning")
    return
  end
  if pda.prompt("Change Password", "New password again:", "", "password", 63) ~= new then
    pda.alert("Passwords", "The two passwords are not the same.", nil, "warning")
    return
  end
  header = new_header(ITERATIONS) -- a new salt too
  key = derive(new, header)
  if save() then
    pda.status("Password changed")
  end
end

-- ---- Events ---------------------------------------------------------------------------------

function app.start()
  local s = pda.API_REVISION >= 1 and pda.screen() or nil
  if s then W, H = s.width, s.height end
  set_menus()
  if pda.API_REVISION < 21 then
    pda.title("Passwords")
    pda.label{id = C_TEXT, x = 8, y = 40, w = W - 16, h = 60, style = "wrap",
              text = "Passwords needs a newer system (pda.h revision 21)."}
    return
  end
  show_locked(pda.read(VAULT) == nil)
end

function app.stop()
  clear_clip()
  key = nil
end

function app.control(id, value)
  if screen == "locked" then
    if id == C_UNLOCK then unlock() end
  elseif screen == "list" then
    if id == C_SEARCH then
      pda.items(C_LIST, list_items(value))
    elseif id == C_LIST and value then
      show_entry(shown[value])
    elseif id == C_NEW then
      show_edit(nil)
    elseif id == C_LOCKB then
      app.menu(M_LOCK)
    end
  elseif screen == "entry" then
    local e = entries[current]
    if id == C_USER_COPY then
      copy(e.user, "User name", false)
    elseif id == C_PASS_COPY then
      copy(e.pass, "Password", true)
    elseif id == C_SHOW then
      reveal = not reveal
      pda.set(C_PASS, masked(e))
      pda.set(C_SHOW, reveal and "Hide" or "Show")
    elseif id == C_DONE then
      show_list()
    elseif id == C_EDIT then
      show_edit(current)
    end
  elseif screen == "edit" then
    if id == E_GEN then
      pda.set(E_FIELDS.pass, generate(16))
    elseif id == E_OK then
      commit_edit()
    elseif id == E_CANCEL then
      if current then show_entry(current) else show_list() end
    elseif id == E_DEL then
      delete(current)
    end
  end
end

function app.row_menu(id, row, item)
  local i = shown[row]
  if not i then return end
  if item == 1 then
    copy(entries[i].pass, "Password", true)
  elseif item == 2 then
    copy(entries[i].user, "User name", false)
  elseif item == 3 then
    delete(i)
  end
end

function app.menu(id)
  if id == M_ABOUT then
    pda.alert("About Passwords", "Your passwords in one vault, encrypted with AES-256 under " ..
              "your password. Leaving the app locks it. Deleting the app deletes the vault: " ..
              "keep a copy of PDA/appdata/passwords/ when you back up. Version 1.0.")
    return
  end
  if not key then return end
  if id == M_NEW then
    show_edit(nil)
  elseif id == M_DELETE then
    if current and (screen == "entry" or screen == "edit") then
      delete(current)
    else
      pda.alert("Passwords", "Open an entry first, or hold its row in the list.")
    end
  elseif id == M_CHANGE then
    change_password()
  elseif id == M_LOCK then
    clear_clip()
    show_locked(false)
  end
end

return app
