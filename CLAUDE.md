# CLAUDE.md: Almanac Apps

Card apps for the Almanac handheld (the OS is in `os/`, a submodule of
github.com/BatteryJuice4/Almanac; read its CLAUDE.md for the project's rules: originality
(§9), power (§3), theme roles and mono first).

- Apps use **only** the public API (`os/sdk/include/pda.h`, Lua in `os/sdk/README.md`).
  An app that needs something new waits for a `pda.h` revision in the OS repo, then the
  `os` submodule moves forward. Check `pda.API_REVISION` and say what is missing on older
  systems.
- Each app is `apps/<name>.pda/` (`main.lua` or a native `app.bin`, `manifest.json`,
  `icon.pbm` from `tools/mkicons.py`).
- Every screen has a test in `tests/` with pictures in `tests/ref/` (mono on the ls044 and
  color on the jdi027). Look at every picture before committing it; a commit that changes
  one says which.
- Use the simulator in `$PDA_SIM_BUILD` (`../Pico-PDA/build-sim`) when it is there: the
  project drive is short of space.
- No polling: read data on start, on Refresh, and with timers at the moments it changes.
- `tests/NAME.post`, if there, runs after a test with the app's data folder as `$1`
  (Passwords: opens the vault with `tools/vault.py`).
- Passwords' vault format (top of its `main.lua`) is user data: change it only with a new
  version line, and keep reading the old one.
- The script language reads `#` as a comment: fixture files with one go in `tests/data/`
  and arrive by `copydir @HERE@/tests/data/...`.
- Planned apps (OS CLAUDE.md §7 items 9 and 10): a number puzzle, more games in Cards; later Browser
  (Rust), Feeds, CalDAV/CardDAV, Offline Maps, Dictionary, Habits, Sheets, Recipes, games.
- Cards: a game module (`klondike.lua`, `spider.lua`) has `new(number, option)`, `draw`,
  `tap` (returns changed, message), `won`, `can_finish`/`finish`, `status`; saves are
  `deck.save` text (read back without running code). A new card game adds a module and an
  entry in `main.lua`'s `GAMES`/`ORDER`.
