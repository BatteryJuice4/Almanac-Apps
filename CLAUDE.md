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
- Native (Rust) apps use the Almanac Rust SDK, the submodule `rust/` (pinned like `os/`;
  move it after an SDK change). `tests/run.sh` builds them for the simulator into
  `build/pkg/` (`@BUILT@` in scripts), with `CARGO_TARGET_DIR=build/rust`; `rust/os` is a
  sparse checkout of only `sdk/native` (cargo-pda's linker script), to save space.
  Build with `CARGO_INCREMENTAL=0`; the drive is short of space.
- New card apps are written in Rust (user, 2026-12-09), not Lua; the Lua apps stay Lua.
  Code shared by apps goes in a crate in `crates/` (no device calls, unit-tested on the
  PC by `tests/run.sh`), used by path.
- `crates/webtext`: `html.rs` (our own HTML to text-view Markdown), `gem.rs` (Gemtext),
  `doc.rs` (a page: blocks, links as `l:N`, parts of 30 KB, ASCII folding: the device's
  fonts draw ASCII only), `url.rs` (RFC 3986 resolving), `feed.rs` (RSS 2.0, RSS 1.0,
  Atom; finding a page's feed), `date.rs` (RFC 822 and ISO 8601 dates). Used by Browser
  and Feeds (`apps/feeds.pda`; its file formats at the top of its `lib.rs`). Test pages
  in `tests/data/browser/` and `tests/data/feeds/`, served by the simulator's `web serve`.
- The API has no time-zone offset: `pda::time::now()` is local time, feed dates are UTC,
  so Feeds shows days as UTC.
- Planned apps (OS CLAUDE.md §7 items 9 and 10): more games in Cards; later
  CalDAV/CardDAV, Offline Maps, Dictionary, Habits, Sheets, Recipes, games; Browser:
  forms and pictures on request.
- Cards: a game module (`klondike.lua`, `spider.lua`) has `new(number, option)`, `draw`,
  `tap` (returns changed, message), `won`, `can_finish`/`finish`, `status`; saves are
  `deck.save` text (read back without running code). A new card game adds a module and an
  entry in `main.lua`'s `GAMES`/`ORDER`.
