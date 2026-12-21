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
  `doc.rs` (a page: blocks, links as `l:N`, parts of 30 KB; `fold_into` keeps what the
  device's fonts draw (`drawn()`, the OS's docs/unicode.md) and maps the rest to ASCII,
  `search_key` is ASCII in lower case for searching and sorting), `url.rs` (RFC 3986 resolving), `feed.rs` (RSS 2.0, RSS 1.0,
  Atom; finding a page's feed), `date.rs` (RFC 822 and ISO 8601 dates), `gopher.rs` (Gopher addresses, menus, text files), `dom.rs` (a page as a tree, 12,000 nodes at most), `css.rs` (the CSS that changes text: selectors, cascade, `@media` for a 360-pixel screen; rules indexed by their last id/class/tag, other declarations dropped); `html.rs` reads a page as it goes (`to_doc`) or walks a tree with its styles (`tree_to_doc`), and the two must agree on a page without CSS (its `trees_as_text` test). Used by Browser
  and Feeds (`apps/feeds.pda`; its file formats at the top of its `lib.rs`). Test pages
  in `tests/data/browser/` and `tests/data/feeds/`, served by the simulator's `web serve`.
- `crates/js` (JavaScript for the Browser: Duktape 2.7, MIT, with our overrides at the end of `duktape/duk_config.h`; a C shim, a small C library for the device, the page model in `src/prelude.js`; see its README). Its tests share one global engine: they take turns (`turn()`), and a looping script needs a host whose clock moves.
- `crates/dav` (CalDAV/CardDAV, no device calls): `xml.rs` (a small XML reader), `ms.rs`
  (WebDAV multistatus, the PROPFIND bodies), `ical.rs` (iCalendar/vCard lines, to-dos as
  VTODOs and back), `plan.rs` (what a sync does from the last state, the device's records
  and the server's resources; the state file format), `b64.rs`. Used by DAV Sync
  (`apps/davsync.pda`, `pda::records` of revision 31; its files at the top of `lib.rs`),
  tested against the simulator's fake server `dav.test` (`dav put/delete/has/missing/
  count/password` in scripts; user sam, password secret). A sync ends with a second
  PROPFIND and `records::list`, so the state holds the ETags and sums as they are after
  the sync's own writes; a both-sides change puts the server's copy on the device as a new
  record and sends it up in the same sync.
- `crates/omap` (offline maps, no device calls): `geo.rs` (Web Mercator "world units",
  2^30 for the world, as `tools/mkmap.py` writes them; distances), `file.rs` (the map
  file: header, tile index, features, names, search; format at the top of
  `tools/mkmap.py`, which is the only writer), `canvas.rs` (1-bit drawing: bands, filled
  polygons with patterns; every line is clipped to one box so a road's edge and middle
  stay parallel), `render.rs` (a view drawn into a canvas, labels kept apart; names come
  through a lookup so the app reads them from the card as needed), `gpx.rs`, `route.rs`
  (2026-12-18: the road graph a tile at a time, the nearest usable road to a point, A* by
  time on foot / by bicycle / by car with a cap on junctions settled, steps with turns). Used by
  Maps (`apps/maps.pda`, revision 32's `fs::documents`/`read_document`; its files at the
  top of `lib.rs`). The map file is the app's own format: change it with a new version
  number and keep reading the older ones. Version 2 (2026-12-10) stores names and title
  in UTF-8 (version 1: ASCII); search ignores case and accents. Version 3 (2026-12-18)
  adds the road graph (junctions per tile, edges with metres, kind, access and name, and
  their shapes) and a 128-byte header. Test town: `tests/data/maps/` (`mkhedgely.py`).
- `crates/sowing` (Mancala's rules, no device calls: sowing past the other store, extra
  turns, captures, the end, and a small alpha-beta engine). Used by Mancala
  (`apps/mancala.pda`).
- `crates/minefield` (the Mines puzzle, no device calls: numbered deals laid after the
  first tap and clear of it, opening, flags, opening round a number, the saved game).
  Used by Mines (`apps/mines.pda`); tests lay deal 42 (its layout is in the test's
  comments' coordinates).
- `crates/chessrules` (chess, no device calls: the rules, SAN, FEN, the outcome, and an
  engine with a node budget so a move takes bounded time; perft counts in its tests run
  slowly in a debug build, a few seconds). Used by Chess (`apps/chess.pda`, its pieces
  drawn as text art in its source, also the icon's knight in `tools/mkicons.py`).
  Chess tests use the Hard level (no randomness) so the device's replies don't change.
- `crates/recipebook` (recipes, no device calls: the Markdown recipe format, quantities
  scaled for the servings, recipes as text-view Markdown with
  `webtext::doc`; `search_key` for searching and sorting, `plain` for file names). Used by Recipes (`apps/recipes.pda`).
- `crates/days` (dates, times of day, CSV fields, no device calls): use it for anything with
  days rather than writing it again; call `set_style` from `pda::time::style()` at the start, then
  `time_words`, `short_day`, `range_words` follow the user's 24-hour and date settings, while
  `clock` and `iso` stay for files (Trips, Time Sheet; Habits has its own, older copy).
- `crates/tones` (no device calls: `beat.rs`, a metronome's ticks worked out from the first one
  so they never drift, and tapping a tempo; `pitch.rs`, the pitch of 4,096 samples, notes and
  tunings; its tests hold every note from 41 to 1,480 Hz to 2 cents). Used by Metronome and
  Tuner, which need `pda.h` revision 39.
- `crates/otp` (login codes, no device calls: SHA-1/256/512 and HMAC in `sha.rs`, HOTP/TOTP
  checked by RFC 4226's and 6238's values, base32, `otpauth://` links read and written). Used by
  Authenticator (`apps/authenticator.pda`; its file at the top of `lib.rs`, opened on a PC by
  `tools/authcodes.py`, checked by `tests/authenticator.post`). Its file is user data: change it
  only with a new version in its first line, and keep reading the old one.
- `crates/musiclib` (Music's library and podcasts, no device calls: the tag cache
  `library.txt`, albums and artists, shuffling, `shows.txt` and `show<N>.txt`, episode file
  names). Used by Music (`apps/music.pda`, `tests/music.txt` with a feed in
  `tests/data/music/`). Podcast enclosures and `<itunes:duration>` are read by `crates/webtext`'s
  feed parser (`Item::enclosure`, `Item::duration`).
- `crates/timelog` (Time Sheet's log, no device calls: `log.csv`, starting and stopping,
  totals; the format at its top). Used by Time Sheet (`apps/timesheet.pda`).
- `crates/timetable` (timetables, no device calls: `file.rs` pages of the file kept in memory
  (640 KB at most), `lib.rs` stops, search, departures, `plan.rs` journeys by RAPTOR, from the
  paper). The file is `tools/mktransit.py`'s (format at its top, the only writer; a new version
  number for changes), made from GTFS. Tests compare the planner with a plain search's answers
  (`tests/data/transit/mkhedgely.py random`); `BIG=file cargo test --release -- --ignored
  --nocapture big` counts what a real city costs. Used by Transit (`apps/transit.pda`).
- `crates/tripbook` (journeys, no device calls: the trip file (format at its top; lines it
  can't read are put at the end of the notes, never dropped), the plan as text-view Markdown
  with links `e:N`, amounts in hundredths, an entry as a VEVENT with floating times that keeps
  the old event's alarm and unknown lines). Used by Trips (`apps/trips.pda`; the event's UID
  is kept in the entry's `Event:` line).
- `crates/crossgrid` (crosswords, no device calls: `json.rs`, a small JSON reader; `.ipuz`
  files into squares and words; the game and the text it is kept as, at its top). Used by
  Crossword (`apps/crossword.pda`; its own puzzles are made by `tools/mkpuzzles.py`: our own
  grids and clues only, never somebody else's puzzle, nor in tests).
- A status line (`dialog::status`) holds about 40 letters: longer messages need `pda::alert`
  (`say()` in Trips and Crossword picks).
- `crates/bible` (Bibles, no device calls): `books.rs` (USFM book codes in listing order,
  English names), `audio.rs` (2026-12-18: recordings in `PDA/music/Bible/<folder>/` matched to
  chapters by file name, for Listen; `tools/getaudio.sh` fetches the BSB's, CC0), `usfm.rs` (one book a file into chapters in `markup.rs`'s form: control
  bytes for blocks, verses, red letters and footnotes), `file.rs` (the `.bible` file,
  "ALBIB" version 1: reader and writer; format at its top), `search.rs` (the index at
  the file's end: folded words, verse lists; phrases checked against the text), `refs.rs`
  (typed references), `render.rs` (text-view Markdown: links `v:`, `n:`, `b:`, `c:`,
  `r:`; `chapter_styled` for revision 35), `fold.rs`, `marks.rs` (bookmarks, highlights,
  notes), `convert.rs` (making a file a step at a time through a `Store`: the device's
  importer and the PC's `make`, the same bytes; `zip.rs`, `inflate.rs` with `Stream` for
  big zipped files), and the other source formats turned into USFM text as they are read:
  `formats.rs` (kinds, sniffing, what a file says about itself), `xml.rs` (streaming XML
  reader), `emit.rs` (the USFM writer, book codes from OSIS/numbers/names), `osis.rs`,
  `zefania.rs`, `usx.rs`, `vpl.rs` (VPL, its XML, tab-separated). Used by Bible (`apps/bible.pda`; the package is named `bibleapp`, as
  the crate takes `bible`) and by `tools/mkbible` (a PC program on the same crate);
  `tools/getbibles.sh` downloads and converts the KJV, WEB and BSB (`--test-data` remakes
  `tests/data/bible/`: cut chapters as USFM and their `.bible` files);
  `tools/getformats.sh` downloads OSIS, Zefania and VPL Bibles and cuts the other
  formats' test files. An import must not depend on its step size or index passes: the
  tests compare small and big steps. The file is the
  app's own format: change it with a new version number and keep reading version 1.
- Card apps' file names: up to 31 letters, digits, `.`, `-`, `_` (`valid_name` in the
  OS's `pda_api.c`); other files in the app's folder are not listed. Apps make names
  that way (spaces as `_`).
- Setting a field's text puts the cursor at the end and scrolls there: a long text in a
  multi-line field opens at its end (no API to move the cursor).
- `crates/sheetcalc` (spreadsheets, no device calls: CSV in and out, cell names, the
  formula language and its errors (listed at its top), moving references when rows or
  columns are inserted or deleted, sorting that takes a row's formulas along). Used by
  Sheets (`apps/sheets.pda`), which draws its grid itself (the API has no clipping: cell
  text is cut to fit by the app).
- `crates/habitbook` (habits, no device calls: days since 1970 in local time, weekday
  masks, streaks and counts, the app's two text files; the format at its top). Used by
  Habits (`apps/habits.pda`). Named so because a crate may not share the app's package
  name ("habits"): Cargo refuses two packages of one name in a build.
- `crates/dict` (dictionaries, no device calls): the file `tools/mkdict.py` makes from a
  WN-LMF WordNet (format at the top of the tool, the only writer; the app's own format:
  a new version number for changes; version 2 (2026-12-10) has UTF-8 text and keys made by
  `key_of`, the same in the tool and the crate, and still reads version 1), looking up (block index in memory, the rest read
  through `Source`), word forms (listed irregular forms, then morphy-style endings),
  entries as text-view Markdown (the text view has no hard line break, so examples are
  quotes and related words bullets). Used by Dictionary (`apps/dictionary.pda`; its
  dictionaries are its own files, read with `fs::read_at`). Test wordnet:
  `tests/data/dict/tiny-wn.xml`, our own definitions (never copy WordNet's into tests).
- `crates/zim` (Kiwix's ZIM files, no device calls): `lib.rs` (the header, MIME types,
  entries by address and by title through `Source`, halving the pointer lists; titles from the
  header's list in older files, else `X/listing/titleOrdered/v1`, read in place when its
  cluster isn't packed; blobs from clusters, zstd and xz unpacked from the cluster's start and
  refused with `Error::TooBig` past `Zim::room`; links; main page; metadata; random articles),
  `xz.rs` (our own xz/LZMA2 decoder, from the specification), `tidy.rs` (Kiwix's HTML made
  ready for the text view: placeholder pictures, the main page's cards, reference marks, the
  infobox after the first paragraph). zstd is `ruzstd/`, a copy of ruzstd 0.9.1 (MIT) whose
  window is the frame's content size (`ruzstd/ALMANAC.md`): change it only there. Used by
  Wiki (`apps/wiki.pda`; wikis are its own files, read with `fs::read_at`, 32-bit offsets, so
  2 GB at most). Test files: `tests/data/wiki/mkhedgely.py`; `ZIM_FILE=... cargo test real_file`
  checks a real one (Kiwix's `wikipedia_en_chemistry_mini` was, 2026-12-18).
- `crates/homeapi` (Home Assistant's REST API, no device calls): entities from `/api/states`
  (`Kind`, `Look`, the state in words, what a tap does: `Call`), the areas through `/api/template`
  (`areas.rs`), the app's file `home.txt` (`file.rs`: server, sealed token, favourites, pins).
  Used by Home (`apps/home.pda`), tested against a pretended server (`tests/data/home`, `web
  pretend` on `ha.test:8123`).
- `crates/laterapi` (wallabag's REST API, no device calls; `mastoapi`'s JSON): the OAuth password and refresh
  grants, entry pages (`Shelf`: unread and starred with their text, archived without), and `library.txt`
  (`Library`: settings, the entries kept, the queue of changes made offline; `merge` keeps reading places and
  queued changes over the server's lists and says which texts to delete). Used by Read Later
  (`apps/readlater.pda`: texts in `a<id>.html`, shown through `webtext::html`; the client secret and refresh
  token sealed with the app key, the password never kept). Tests: `tests/data/later`, `tests/readlater.txt`.
- `crates/tidecalc` (tides from harmonic constants, no device calls): `lib.rs` (NOAA's 37
  constituents with Schureman's arguments and nodal factors; V0 at the year's start and f, u
  at its middle, as NOAA works them out, the two years blended over the 12 hours each side of
  New Year (UTC); `Tide::height`, `rate`, `extremes`), `station.rs` (the `.tide` text format,
  NOAA's harcon.json + datums.json turned into one), `index.rs` (the built-in station list,
  `apps/tides.pda/stations.txt` from `tools/mktides.py stations`: search, nearest). Checked
  against NOAA's predictions in `tests/data/tides/` (3 mm, 90 s): a change to the table or the
  formulas must keep them passing. Used by Tides (`apps/tides.pda`; times in the device's zone
  from `pda::time::utc()`; tests pretend NOAA's server with `web pretend`).
- `crates/medbook` (medicines and doses, no device calls): `medicines.txt` (tab-separated) and
  `taken.csv` (a doctor may read it: keep the name column), doses by day, marking (what is left
  follows), `next_times` for the reminders, adherence. Used by Medicines (`apps/medicines.pda`):
  the system's four reminders always hold the next four times with doses still to take, set again
  on start, on every change, on a reminder and by an hourly background run (`launch_reason()`
  `Background`: `arm()` then `pda::exit()`, nothing drawn).
- `crates/budgetbook` (budgets, no device calls): expenses as Expenses' record lines
  (`id,date,category,amount,payment,vendor,note`), `budget.txt` (`start`, `limit` lines;
  unknown lines kept), budget months from any start day (1-28), the month's lines, history and
  suggestions. Used by Budget (`apps/budget.pda`), which reads Expenses with
  `records::read_all(Kind::Expense)` (revision 63: one call, not a `get` for each) on its first
  `Redraw`, so the permission question appears over the app, never the launcher.
- `crates/workoutlog` (no device calls): `workouts.txt` blocks (`== YYYY-MM-DD HH:MM Name`,
  `time`, `note`, `Exercise: sets` lines; unknown lines kept) and `routines.txt` (the same blocks,
  no date), sets as `60x8`, `x20`, `1:30`, `3.2km/18:40` (tenths of a unit, hundredths of a km
  or mi), Epley's best single lift, last time, progress, weeks running, and `next_set` (the
  routine's set at this place, else last time's). Used by Workouts (`apps/workouts.pda`); its
  test data's `settings.json` sets the app's settings.
- `crates/stocklist` (no device calls): `items.csv` with a header row (`id,name,quantity,low,place,
  category,value,bought,warranty,serial,note`; columns found by name, other columns kept after
  ours, a file without our header read in our order, a blank quantity is one), running low at or
  below `low`, views (all, low, warranties, a place), worth, the shopping list, barcodes (`barcode_key`:
  digits only, a UPC-A as its EAN-13; the column written only once the file has it or a thing has one). Used by Inventory
  (`apps/inventory.pda`), which asks for records only when Shopping List adds to To Do.
- A list's row menu opens on a hold inside a row: hold a row's middle in tests, not its top edge.
- `crates/ircchat` (no device calls): IRC messages (`Message::parse`, `line`, which always puts text after
  ':'), what the user types (`parse_input`: `/join`, `/me`...), and a `Session` (windows with lines, topic,
  people, unread counts and mentions; `handle` a server line, `input` the user's, `restart` to reconnect
  keeping the windows), `networks.txt`, and `render` (a window as the text view's markup, user text
  escaped). Used by Chat (`apps/chat.pda`), tested against the simulator's `irc.test` (`os/sim/irc_fake.c`,
  script `irc ...`). A script's `#` starts a comment anywhere on a line: type channels without it
  (`/join help`, `irc say bob almanac ...`), and `%23` for a `#` inside `irc say` text. The fake also has SASL
  (password `secret`), a self-signed port 6698 and `irc mute` (the keepalive's test). A status line
  (`dialog::status`) goes with `Event::Redraw`: handle it with `pda::form_draw()`, and never clear a status just
  before a modal dialog (its loop takes the redraw). Return in a field presses the form's default button (the
  `BUTTON_DEFAULT` style), unless a word suggestion is showing; apps never see Return while a field has focus.
  App files' names are at most 31 characters.
- `crates/plotmath` (no device calls): expressions in x as people write them (`parse`: implicit
  multiplication, `sin x` taking the factors after it, `√`, `²`, `y1(...)`; errors with a position),
  `eval` in radians or degrees (NaN where there is no value), `fmt`/`fmt_digits`, `nice_step`, the
  `View` and its pixels, `polylines` (broken at jumps and asymptotes), `clip`, `fit_y`, and Find's
  `zeros`, `extremes`, `meets`, `integral`, `slope`; `graph.txt` (`parse_doc`, `doc_text`). Used by
  Graph (`apps/graph.pda`), which draws the graph itself and handles `Event::Redraw` by redrawing it.
  A table's column widths: only one may be 0 (it takes what is left).
- `crates/outlinedoc` (no device calls): an outline as a flat list of items with depths (`Outline`,
  `Node`: text, note, `task`, `folded`), its editing (`add_after` as Return does, `add_child`, `indent`,
  `outdent` to after the parent's branch, `move_up`/`down` by branches, `delete`/`restore`, `visible`
  with folds, a focused branch and hidden ticked items), Markdown lists in and out (`parse_md`: any
  list marks and indents, headings nest what follows, indented lines are notes; `to_md`), the title as a
  first-line heading (`split_title`, `with_title`), OPML (`parse_opml`, `to_opml`), `wrap`. Used by
  Outliner (`apps/outliner.pda`), which draws the tree in a gadget and times a hold itself.
- `crates/pixelgrid` (no device calls): pictures of up to 64 x 64 pixels in 16 inks (`Art`, `INKS`; the
  inks' order is in the files people have only as PNG palettes, so it may change, their colors may not),
  the drawing tools with a mirror, `History` (Undo and Redo), `shade` (an ink as a pattern of the panel's
  colors), PNG files written stored and read in any non-interlaced kind (`read_png` also says whether
  every color was an ink: if not, the file must never be written over), `inflate.rs` (a copy of
  `crates/bible`'s: keep the two alike). Used by Pixels (`apps/pixels.pda`), whose `blit` draws any
  rectangle of patterned pixels as one 1-bit image a color. Its tests' pictures come from
  `tests/data/pixels/mkpixels.py`; `pngcheck.py` there checks a written PNG with Python's zlib.
- `crates/stepseq` (no device calls): tunes (`song.rs`, the `.tune` text format at its top: user data, change
  it only with a new version in its first line; lines not understood are kept), `time.rs` (steps turned into
  any unit from the start, with swing, so nothing drifts), `synth.rs` (whole-number synthesis at 16,000 samples
  a second: overtones under the limit only, the same samples whatever size of part is asked for; `WAV=file cargo
  test wav_out` writes the example to listen to), `buzz.rs` (one tone at a time for the beeper: chords as fast
  turns, drums as clicks), `midi.rs`, `extra.rs` (rhythms, the example tune). Used by Melody
  (`apps/melody.pda`), which draws its grid, keys and order itself, keeps one list of what is due for the
  system's one timer (`arm`), and stops a long `pda::beep` with a 1 to 8 ms one. A pattern's loop on the speaker is
  a file of about 16 s played again at its end; a changed pattern is made again when it next comes round.
  Its files are checked by `tests/data/melody/filecheck.py`. `PenUp`'s place may be past the last `PenMove`.
- `crates/tabletop` (no device calls): `reversi.rs`, `checkers.rs` (both checked by the published counts of
  games), `go.rs` (area scoring, earlier positions never repeated; Monte Carlo tree search in slices;
  `Thinker`), `backgammon.rs` (places counted the mover's way; every legal play judged). Each game is a line
  of text (`to_text`). `cargo test --release -- --ignored --nocapture cost` says what a move costs. Used by
  Board Games (`apps/boardgames.pda`): `lib.rs` is the frame, levels, Undo and files, each game a `Table`.
- `crates/numgrid` (no device calls): Sudoku and More or Less, made by taking numbers out while `Solver` still
  finds the rest by reasoning (so one answer, no guessing), hints, notes, undo, the text format (`to_text`).
  A saved game holds its puzzle's number and the numbers given: a change to `make` gives other puzzles for the
  same number and drops games being played, so avoid it. Used by Number Puzzles (`apps/numberpuzzles.pda`);
  its tests' files come from the `a_file` test.
- `crates/moodlog` (no device calls; uses `crates/days`): a day's mood, night, tags and note in `log.csv` (user
  data: add columns only at the end, and keep lines not understood), averages, `patterns` (the mood with and
  without something). A night belongs to the day of getting up; bed times are averaged from noon, so both sides
  of midnight agree. Used by Mood and Sleep (`apps/moodsleep.pda`).
- `crates/matrixapi` (no device calls; uses `mastoapi`'s JSON and `ircchat`'s escaping): Matrix's client-server API
  for Chat (`apps/chat.pda/src/matrix.rs`): the well-known lookup, password or access-token sign-in, `/sync` with a
  filter (rooms, names, members, lines, invitations, unread counts), older lines, sending, receipts, join and leave;
  `account` (`matrix.txt`, the token sealed with Chat's `keys.rs` through `Masto::seal_token`). One sync is open only
  while a Matrix account is shown (long poll, 30 s pause after an idle answer). No end-to-end encryption: encrypted
  rooms say so and are never sent into. `web pretend` matches the first registered path, so a specific room's
  answer goes before `rooms/*`. Tests: `tests/data/matrix` (invented people) and `tests/chat_matrix.txt`.
- `crates/mastoapi` (no device calls; uses `crates/webtext`): Mastodon's API for Chat (`apps/chat.pda/src/mastodon.rs`):
  `json` (JSON read in place, no tree: a page of posts is 100 KB), `Post`/`Notice`/`Talk`/`Profile`/`Relation`,
  `content` (posts' HTML as pieces, then markup), `show` (screens as markup; link targets `post:`, `user:`, `tag:`,
  `pic:`, `older`, `newer`, `show`), `account` (`mastodon.txt`, the sign-in page). The token goes only to its own
  server, without following redirects, and is sealed in the file (Chat's `keys.rs`: a random key in `key.txt`, sealed
  with `pda::crypto::app_key()` and the user's password if they set one); never write one open. Tests use answers made by `tests/data/mastodon/make.py` (invented people;
  never keep real posts) through `web pretend`. A status line taken away before a dialog blanks the screen behind it:
  `dialog::status(None, 0)` and `form_draw()` go after the dialog.
- A label holds 63 bytes: longer texts need a label for each sentence. `filehas` reads text files only
  (check a binary one in the test's `.post`).
- **App file names hold only letters, digits, `.`, `-` and `_`** (no spaces), at most 31 bytes:
  keep a name people choose inside the file (`outlinedoc::file_name` makes a safe one). A script's
  `#` starts a comment, so `filehas` cannot look for one. A list's row menu opens just under the row.
- A field with focus adds the system's Edit menu between the app's menus: tests tap the
  menus after it.
- Plugging in the simulator's GPS module opens the GPS app and starts it recording a
  track (`2026-12-09_090002.gpx`): tests plug it in first, then open their app.
- The API has no time-zone offset: `pda::time::now()` is local time, feed dates are UTC,
  so Feeds shows days as UTC, and DAV Sync's DTSTAMP is local time marked Z.
- Planned apps (OS CLAUDE.md §7 items 9 and 10): more games in Cards; later
  games; Browser:
  forms and pictures on request.
- Cards: a game module (`klondike.lua`, `spider.lua`, `freecell.lua`, `pyramid.lua`, `golf.lua`; 1.1, 2026-12-19) has `new(number, option)`, `draw`,
  `tap` (returns changed, message), `won`, `can_finish`/`finish`, `status`; saves are
  `deck.save` text (read back without running code). A new card game adds a module and an
  entry in `main.lua`'s `GAMES`/`ORDER`.

## Devices worked with keys (2026-12-20)

The OS may run on a phone without a touch screen (`pda-sim --device phone`). Controls work there by
themselves; **an app that draws what the user taps lists it** with `pda::spots::show` (Lua
`pda.key_spots`, `pda.h` revision 65), again after anything that moves it: the arrows move a frame, OK is
a tap. `spots::at()` is `Some` only while the keys are in use: hints then say OK rather than tap. Maps,
sheets and graphs take the arrows themselves (`Edges::ALL`). Texts say "Choose", not "Tap", where both
are right. Tests: `tests/flip*.txt`, with a `# device: phone` line.
