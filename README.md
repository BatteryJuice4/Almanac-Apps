# Almanac Apps

Apps for the Almanac handheld that are installed from the memory card, rather than built
into its firmware. Each one is a `.pda` package (a folder) that uses only the public app
API, `pda.h` and its Lua bindings.

| App | Language | What it does |
|---|---|---|
| [Today](apps/today.pda) | Lua | The day at a glance: the weather from Weather's last forecast (with any alert), the day's events, to-dos that are due, your apps' glance cards (system revision 51, when they are turned on in Settings ▸ Glance Cards), unread messages and the battery. Preferences: the weather on or off, 1 to 3 days of agenda, undated to-dos, the footer. |
| [Sky](apps/sky.pda) | Lua | The sun and the moon for a day at the home city or the GPS module's position: sunrise, sunset, dawn, dusk, daylight and its change, a bar of the day's light, the moon's phase (drawn), rise and set, and the next full and new moons. Low-precision Astronomical Almanac formulas (`astro.lua`): the sun within a minute or two, the moon a few minutes. **Star Chart** (View menu): the sky overhead at an hour (the evening's first dark hour when opened by day), the horizon as a circle with north at the top: stars to magnitude 4.5, the five bright planets, the moon, our own constellation figures or the bright stars' names; the arrows move an hour, a tap names a star or planet and says where to look. |
| [Chess](apps/chess.pda) | Rust | Chess against the Almanac (Easy to Hardest) or two players on one device: tap a piece to see where it can go, then the square; castling, en passant, promotion, check, mate and the draws (stalemate, repetition, fifty moves, too little material). Undo, a numbered move list, the board turned round, the game kept between runs. Our own engine (`crates/chessrules`, alpha-beta with a budget of positions per level) and our own pieces. |
| [Mancala](apps/mancala.pda) | Rust | The traditional six-pit sowing game, against the Almanac (Easy, Medium, Hard) or two players on one device: extra turns from the store, captures from empty pits, 3 to 6 seeds a pit, the game kept between runs. |
| [Mines](apps/mines.pda) | Rust | Find the mines in a field of hidden cells: a tap opens a cell (the first always opens an area), a hold or a tap with Flag ticked marks a mine, a tap on a number with its flags placed opens round it. Small, Medium and Large, a clock, best times, numbered deals (play one again), the game kept between runs. Our own drawings. |
| [Cards](apps/cards.pda) | Lua | Patience games played with the stylus: Solitaire (turn one or three), Spider (one, two or four suits), FreeCell, Pyramid and Golf. Tap a card, then where it goes; tap it again to send it home. Numbered deals (play a deal again), undo, the game kept when you leave, won/played counts. Our own card faces. |
| [Tens](apps/tens.pda) | Lua | An original number puzzle: drag through neighbouring digits that add up to ten to clear them; the cells above fall. A path of n cells scores n x n, clearing the board doubles the score. Numbered deals, undo, hint, best score. |
| [Flashcards](apps/flashcards.pda) | Lua | Decks of question-and-answer cards studied with Leitner boxes (a known card comes back after 1, 2, 4, 8, then 16 days; a missed one today). A few new cards a day (Preferences), cards made on the device, decks copied in as `.tsv` files (Anki's plain-text export works), an example deck to start. Send To from another app makes a card (1.1): Reader's Show Reading sends a Japanese word with its reading; the first line is the front. A Speak button reads the card aloud with the system's voices (Japanese in the Japanese voice), and Read cards aloud in Preferences does it by itself. |
| [Habits](apps/habits.pda) | Rust | Things to do every day or on some days of the week, ticked off each day: a week strip to choose the day (days with everything done are marked), each habit's streak, and hold a row for its details (a month of the days it was done, streak, best run, the month's share) or to edit or delete it. Days a habit isn't due don't break its streak. Plain-text files in `PDA/appdata/habits/`. |
| [Journal](apps/journal.pda) | Lua | A page for every day with a mood (stars): back and forward a day, a calendar marking the days with pages, Find across all pages. Each page is a Markdown file, `PDA/appdata/journal/2026-12-09.md`, readable on a computer. |
| [Passwords](apps/passwords.pda) | Lua | A password keeper: titles, user names, passwords, web sites and notes in one vault encrypted with AES-256-GCM under a master password (PBKDF2). Search, copy (a password leaves the clipboard after a minute), a password generator, Change Password. Leaving the app locks it. |
| [Browser](apps/browser.pda) | Rust | Web pages as text, Gemini capsules and Gopher holes: headings, paragraphs, lists, quotes, bold, links, tables a row a line, pictures as links that show them when tapped (PNG and JPEG, fetched only then; decoration and tracking pixels left out; our own converter). Page styles (CSS, on unless switched off in Preferences or Settings, App Settings) where they change the text: hidden parts, menus in a row, bold, upper case, list markers, `::before`/`::after`, red text and highlights; linked sheets fetched first and kept for the site's next pages. Scripts (JavaScript, off unless switched on, or on for a site from Page, JavaScript on This Site...): Duktape runs them over the page, external scripts fetched first; buttons and links with handlers, `javascript:` links and timers work, and the page is shown again when they change it. Article View (Page menu): only the page's main article, without its menus, sidebars, comments and footer (found by our own scoring), until turned off. Back and Forward (the last pages are kept in memory, so they come back at once where you were reading, with what you typed in their forms), a start page with bookmarks and recent pages, long pages in parts, Find, Save for Reader (a book on the card), Copy Address and Send Page... (to Memo Pad, Mail, Messages and other apps that take text), a home page. Read Aloud (Page menu, 1.6; pda.h revisions 75 and 76): the part shown read in the voice of Settings ▸ Voices, the word heard selected in the page, on to the next part at its end. Forms: their boxes, check boxes, lists and buttons in the text; a tap changes one (a search box asks for its words and sends them at once, other forms then list their fields with their buttons), sent by GET or POST; a password over plain http asks first. Gemini capsules' certificates are trusted the first time; their questions are asked. Gopher menus, text files and searches (files that are not text are not opened). |
| [Feeds](apps/feeds.pda) | Rust | RSS and Atom feeds as text: add a feed's address or a web site's (its feed is found from the page), new items counted per feed, an item's text (its pictures, PNG and JPEG, shown when tapped) and its own page, Next, mark read or unread (hold a row), Check, Save for Reader, Copy Address. Preferences: check when opened, items kept per feed, hide read items. |
| [DAV Sync](apps/davsync.pda) | Rust | Date Book, To Do and Address kept in step with a CalDAV and CardDAV server (Nextcloud, Radicale, Fastmail...): Set Up finds the account's calendars, task lists and address books (pick one of each when there are several), Sync Now sends and receives new, changed and deleted records; when a record changed on both sides, both copies are kept. To-dos travel as VTODOs. |
| [Maps](apps/maps.pda) | Rust | Offline maps of OpenStreetMap data, made on a computer (below) and read from the card: roads, paths, railways, rivers, water, parks, woods, buildings, places and their names, drawn by the device. Drag to move, + and - (or the up and down buttons) to zoom, tap a spot for its position. Find searches the map's names; GPS shows and follows the GPS module's position; Show Track draws one of the GPS app's tracks with its length; Places keeps marked spots (nearest first); Measure Distance adds up a line of taps. Directions (1.1) finds the quickest way along the roads from the GPS position or a chosen start to a tapped spot or a place, on foot, by bicycle or by car, with its length, time and steps. |
| [Dictionary](apps/dictionary.pda) | Rust | A WordNet on the card, made on a computer (below): type in the search field and the list opens at that place, like a paper dictionary; Look Up (or Return) or a tap shows the word's meanings by part of speech, with examples, its other words and related words ("kind of", "kinds", parts, opposites) as links to follow, and Back. Forms such as "mice" and "running" find their words. Random Word, Find in Entry, several dictionaries. |
| [Sheets](apps/sheets.pda) | Rust | CSV files as spreadsheets: a grid with column letters and row numbers, a tap to choose a cell, its text in the field above, OK (or Return) to enter it and move down; dragging scrolls. Formulas (`=SUM(B2:B9)`, `=B2*C2`, `IF`, `AVERAGE`, `ROUND` ...) are worked out when shown and saved as typed, so the file stays plain CSV. Insert and delete rows and columns (formulas follow), sort by a column, a headings row kept in view, Go To. Files are `.csv` (`,` or `;`) and `.tsv` in `PDA/appdata/sheets/`: Files copies them in and out. |
| [Recipes](apps/recipes.pda) | Rust | A cookbook of Markdown files (`# title`, `Serves:`, `Time:`, `Tags:` lines, `## Ingredients`, `## Method`, `## Notes`; the format is at the top of `crates/recipebook`): a list with a search over titles, tags and ingredients; a recipe with a servings stepper that scales the quantities (`1 1/2`, `½`, `2-3`, `1.5 kg`); a shopping list whose ticked lines go to To Do (it asks once to use To Do's records); an editor. Files in `PDA/appdata/recipes/`. |
| [Trips](apps/trips.pda) | Rust | A page for every journey: the plan by day (flights, trains, stays, things to see, each with its place, booking code and note), what to pack, what was spent (totals by kind, a CSV file) and notes. A plan entry can be in Date Book too: changing it changes its event, whose alarm is kept. While a trip is on, the app opens on it with today first. New trips start with your own packing list; things to pack go to To Do. Trips are Markdown files in `PDA/appdata/trips/` (the format is at the top of `crates/tripbook`). |
| [Crossword](apps/crossword.pda) | Rust | Crosswords in the open `.ipuz` format, written in with the pen or a keyboard: the word's squares marked, its clue under the grid, all the clues on a page (tap one to go there), blocks, bars, circles and letters given, grids to 40 squares a side in two sizes. Check or show a letter, a word or everything when the file has its solution. Games are kept as they are. Four small puzzles of our own are built in (`tools/mkpuzzles.py`); copy others' `.ipuz` files to `PDA/appdata/crossword/`. |
| [Time Sheet](apps/timesheet.pda) | Rust | Hours worked on projects: choose one, Start and Stop (the clock goes on with the app closed or the Almanac off; choosing another project while it runs goes on with that one), or write hours down later; the day's entries, the week by project and by day, each project's hours in all. The log is a CSV file (`PDA/appdata/timesheet/log.csv`); a week or a month can be saved as one too, with the hours as numbers. |
| [Metronome](apps/metronome.pda) | Rust | A steady beat from 30 to 250 a minute, heard from the buzzer and seen as a row of squares: set by slider, buttons or tapping along; 1 to 12 beats in a bar, each in up to 4 parts, the first one higher. The Almanac stays on while it runs. |
| [Tuner](apps/tuner.pda) | Rust | Hears one note through the microphone (the audio or camera module's, or one built in) and shows how far off it is: any note, or the strings of a guitar, bass, ukulele, violin, viola, cello or mandolin; A4 from 430 to 450 Hz. |
| [Bible](apps/bible.pda) | Rust | Translations on the card, read a chapter at a time: headings, paragraphs, poetry, verse numbers and footnotes (tap a mark for its note); Prev and Next (or the left and right buttons), the up and down buttons scroll, the place is kept. Go To by a typed reference ("jn 3:16", "1 Cor 13", "Ps 23") or by a book and its chapters; the translation's popup switches at the same place; tap a verse number to bookmark, highlight (three marks), write a note on, copy or compare it in every translation on the card, or see its cross-references; Bookmarks lists them all. Today shows a verse of the day and a reading plan (three built in, or your own `plan-NAME.txt`); Side by Side shows a second translation beside (two columns on wide screens, verse by verse on narrow ones). From system revision 35 verse numbers are small and raised, poetry is indented and the words of Jesus are red on colour screens. Search for words or a "quoted phrase" in the whole Bible, a testament or the book being read (case and accents ignored). The KJV, WEB and BSB are made on a computer (below); any other translation in USFM, USX, OSIS, Zefania XML, VPL (one verse a line) or a tab-separated table, or a zip of it such as eBible.org's, copied to the app's folder is imported on the device (Options ▸ Import Translation...), its title and language taken from the file when it gives them. Listen (1.2) plays a recording of the chapter and the chapters after it, the page following along: recordings go in folders of the card's `PDA/music/Bible/`, a file a chapter, matched by name (below); a folder named as the translation (`WEB`) is its own, the others are chosen in Listen ▸ Recording.... From 1.3 the player's panel (Music's: « -15s Pause +30s » and a place slider) shows under the chapter, Listen ▸ Speed... sets 0.75x to 2x, and a chapter with no recording is read aloud in the translation's language with the system's voices (system revision 75, the 16 MB boards' memory; voices in `PDA/voices`), the panel's ‹ › stepping a verse and the page following the voice; from 1.4 (system revision 76) the word being read is highlighted. |
| [Power Log](apps/powerlog.pda) | Lua | The battery now and an estimate of the time left; a chart of the last day or week; time on and off, wakes (by you, alarms, or the system for mail and weather) and charges; the power events, newest first. |
| [Transit](apps/transit.pda) | Rust | Timetables of buses, trains and ferries without a connection, made on a computer (below) from the GTFS file an agency publishes: find a stop by part of its name or by the GPS's position, see what leaves next (or at another day and time), tap a departure for the run's stops, save stops. Journey plans the way from one stop to another with up to five rides and short walks: up to four journeys, each with its changes and waits. It can't know about delays. |
| [Authenticator](apps/authenticator.pda) | Rust | Two-step login codes (TOTP and HOTP, RFC 6238 and 4226) for sites and services: add an account by typing the secret a site shows, from an `otpauth://` link (a QR code scanned with the camera module, a link opened by another app, a copied link) or from a file of links; tap it to copy its code (taken off the clipboard after 30 seconds). Kept encrypted with your password; Show as QR Code moves an account to another device. |
| [Music](apps/music.pda) | Rust | The card's songs (MP3, Opus and WAV in `PDA/music/`, in folders if you like) by title, album and artist, played as a list or shuffled; and podcasts: shows added by their feed's address, episodes downloaded to `PDA/podcasts/` (resumed if a download stops) and played from where you left off; and audiobooks: a folder for each book in `PDA/audiobooks/` (its files the chapters), played on from where you stopped, at 0.75x to 2x with the pitch kept. While something plays, a panel under the list has a place slider and buttons for the previous and next song or chapter and to jump back 15 s and on 30 s (10 s for songs; hold to keep going). The system plays them, so the music goes on when Music closes; the note at the top of the app list opens Now Playing. |
| [Wiki](apps/wiki.pda) | Rust | Offline wikis from Kiwix's library (Wikipedia, Wiktionary, Wikivoyage and many more, as `.zim` files copied to `PDA/appdata/wiki/`): it opens on the wiki's main page; type in the search field for titles that start so (case aside); an article is shown as text with its links, which open other articles in the wiki (outside addresses go to the app that opens them), Back, long articles in parts, PNG and JPEG pictures when tapped. Random Article, Find in Article, several wikis, the article last read kept. Files of up to 2 GB; files made since 2021 (zstd) and older ones (xz) both read. |
| [Tides](apps/tides.pda) | Rust | Tide predictions worked out on the device from a station's harmonic constants, as NOAA does them: a day's curve with now marked, its highs and lows, the height wherever the pen touches it, other days by the arrows or the date. Stations: any of NOAA's 1,374 found by name or nearest the GPS or the home city, downloaded once and then used with no network; or a `.tide` file written by hand from another office's constants (format in `crates/tidecalc/src/station.rs`) or made by `tools/mktides.py`, copied to `PDA/appdata/tides/`. Metres or feet (App Settings). Not for navigation. |
| [Medicines](apps/medicines.pda) | Rust | What to take when: each medicine's dose, up to four times a day on chosen weekdays, or none for one taken as needed. A day's doses as a check list (hold one for Taken, Skipped, Not Yet or its history), missed ones marked, Take Now for an extra or as-needed dose, other days by the arrows or the date. Counts what is left and warns when a week or less remains; each medicine's history (how many doses were taken in the last week and month). Reminders ring at the next four times with doses to take, even while the device is off (kept set by an hourly background run). Its files are plain text: `medicines.txt` and `taken.csv`, which a doctor can read. Not medical advice. |
| [Budget](apps/budget.pda) | Rust | A month's limit for each category of Expenses, and how the month is going: everything spent against the limits' total, then a bar for each category with a mark for the share of the month gone (and what can still be spent each day). The spending is Expenses' own, so nothing is typed twice: an expense added, changed or deleted here is one in Expenses. A category shows its last six months and this month's expenses. Limits suggested from the last three months' average; months can start on any day up to the 28th (a payday). The budget is a small text file, `budget.txt`. |
| [Workouts](apps/workouts.pda) | Rust | A training log. Start a workout from a routine (the exercises and the sets to aim for) or empty, and add each set as it is done: weight and reps, reps alone, a time, or a distance with its time. An exercise shows last time's sets and the routine's goal, fills in the next set, and starts a rest countdown that sounds when it ends. Progress draws an exercise's best set in each workout (for weights an estimated best single lift). The log counts this week's workouts and the weeks running. Kilograms or pounds, kilometres or miles, and the rest time are in Settings ▸ App Settings. Plain text files, `workouts.txt` and `routines.txt` (`60x8 x20 1:30 3.2km/18:40`). |
| [Inventory](apps/inventory.pda) | Rust | The things you keep, at home, in a workshop or a small shop: how many, where, what kind, what one is worth, when it was bought, its warranty and serial number. Search, or show one place, what is running low (give a thing a number to be *low at*) or the warranties ending soonest. Hold a row to use one up or add one. With a camera (built in or the camera module), Scan reads a product barcode (EAN-13, UPC-A, EAN-8): it opens the thing with it, or starts a new one with it; the editor's Scan fills in a thing's barcode. The report gives the worth of everything and of each place, what is running low and the warranties; its Shopping List adds the running-low things to To Do. The list is one CSV file, `items.csv`: a spreadsheet opens it (columns found by name, other columns kept; a `barcode` column once a thing has one), and Almanac Desktop syncs it. |
| [Chat](apps/chat.pda) | Rust | IRC, Mastodon and Matrix. For IRC, keep the networks you use (server, port, secure or not, nickname, channels to join, and signing in with NickServ or SASL; the password is asked at connect and never saved), connect to one, and talk in its channels and private windows, chosen from a popup that counts what came while you were elsewhere and marks mentions; a "new" mark shows where you left off. Typing at the bottom, Return sends; `/join`, `/part`, `/me`, `/msg`, `/query`, `/nick`, `/topic`, `/whois`, `/list`, `/away`, `/back`, `/ignore`, `/unignore`, `/close`, `/quote` and `/quit` (`/help` lists them). Web addresses open in the app that opens them, channel names join the channel; Channel List shows the server's channels, the busiest first. People lists a channel's people: talk privately, mention, who is, ignore (kept per network). Find... searches the window's lines. Reading back keeps your place while lines come. A quiet server is pinged, and a broken connection is tried again by itself, waiting longer each time; a server with its own certificate can be trusted, with a warning if it ever changes. Times, the sound, monthly logs in the app's folder and staying on while connected are in Settings ▸ App Settings. Chat stays connected only while it is open. **Mastodon:** tap Mastodon..., give your server, scan the QR code with a phone, let Chat in and type the code the page shows (or put it on the card as `PDA/appdata/chat/code.txt`); several accounts can be kept. Read Home, Notifications, private talks, the server's Local posts, bookmarks, favorites, tags and people's pages; open a post for its replies; reply, boost, favorite, bookmark, vote, follow, mute and block; write posts for everyone, quietly, for followers or only for those named, with a warning if you like and the characters left counted (an unfinished one is kept); edit or delete your own posts (More ▸ Edit...: the words and the warning, as the server keeps the audience). Pictures show with their descriptions; posts behind a warning open when you ask; your server-side filters count. New mentions are looked for every three minutes while Chat shows Mastodon. Not yet: attaching pictures, polls of one's own, lists. The keys to the accounts are sealed (AES-256-GCM) with a key kept in the device, so a lost or copied card opens nothing; on another Almanac, or after this one's memory is erased, you sign in again. Options ▸ Password... adds a password, asked the first time you open Mastodon after starting Chat, against somebody who has the Almanac itself. Unfinished posts (`draft.txt`) are not sealed. To sign out, hold the account and tap Delete. **Matrix:** tap Matrix..., give your Matrix ID (@name:server) and sign in with your password or an access token from another Matrix app; the homeserver is found by itself. Rooms (named, or by who is in them) are in the popup with their unread counts, invitations first (Join, Decline or Later); write at the bottom (`/me` too), Matrix ▸ Older Messages reads back, Join a Room... takes an address such as `#room:server`, Leave Room... leaves. New lines and mentions come while the account is shown (a mention or an invitation sounds). Encrypted rooms are read and written too (1.6: Olm and Megolm, with a copy of vodozemac): Chat makes this device's keys at sign-in, a line whose key has not come shows "waiting for its key" and is read when it comes, and writing gives the room's key to every device of every member first. Options ▸ Encryption... shows this device's key and whether it is verified (1.7: cross-signing): on an account without cross-signing, Set Up makes its keys (your password is asked) and shows a recovery key to write down; otherwise Verify compares emoji with another of your devices, which then sends the keys, or Recovery Key takes the key (or its passphrase) and reads them from the server's secret storage. Either way this device is signed as yours. Matrix ▸ Verify Person... compares emoji with someone in the room shown, and their identity is then signed; a request from another device or person is asked about as it comes. A line from a device its owner has not signed shows "(unverified device)" once you have verified them. Older lines (1.8): once this device is verified, a line waiting for its key is asked of your other verified devices, and read from the server's key backup if the account has one (its key comes with the recovery key or from your other device; Chat fetches only the keys of lines it shows, one at a time); such a line shows "(key from backup)", since a backup can't show who made a key. Chat answers your other verified devices' requests for keys it has, and adds the keys it makes and gets to the backup, so other apps can read what was said here. Verifying by QR code (1.9; the system's revision 70): when the other app can scan, Chat shows a code instead of starting with emoji; scan it with the other device, tap Scanned once it says it worked (Emoji switches, Stop ends). A sign-in by access token shares the other app's device and its keys, so there encrypted rooms stay unreadable: sign in with a password for them. The token is sealed like Mastodon's, and the encryption keys (`e2ee-<account>.txt`) are encrypted with a key sealed the same way. |
| [Graph](apps/graph.pda) | Rust | A graphing calculator. Up to six functions of x, written as you would on paper (`2x^2 - 3`, `sin x`, `√(x+1)`, `(x+1)(x-2)`, `y1(x-2)` to use another), drawn together, each with its own line (dashes and dots in black and white, colours on a colour screen). Drag the graph to move it, `-` and `+` to zoom, Fit for the height of what shows; tap a curve or use Trace to read values along it (the arrow buttons move along it and between curves). Find: zeros, lowest and highest points, where two meet, the value and slope at an x (with the tangent drawn), the area under a curve (shaded). A table of values from any x by any step, and a Window page (the ranges, radians or degrees, a grid). Kept in `graph.txt`. |
| [Outliner](apps/outliner.pda) | Rust | Outlines of anything: plans, notes, lists of lists. Each item can have items under it, a note and a check box; a parent shows how many boxes under it are ticked. Tap an arrow to fold or open, a box to tick it, the text to edit it in the line at the bottom; Add (or Return) makes the next item, and the arrow buttons move the chosen item out, in, up and down with everything under it. Hold an item to add one under it, write its note, focus on its branch, copy or send it, or delete it (with Undo). Find, Fold All, Open All, Hide Ticked Items. Each outline is a Markdown list with its title as a heading (`Garden.md`), so any editor reads it and Almanac Desktop syncs it; OPML files put in the folder can be imported, and any outline exported as OPML for other outliners. |
| [Pixels](apps/pixels.pda) | Rust | Pixel art: icons, sprites and patterns up to 64 x 64, in 16 inks (black, white, three grays, ten colors, transparent). Pencil, eraser, line, fill, box and oval (tap again for filled ones), a dropper, and moving the picture round; a mirror, zoom (drag in the small picture to look elsewhere), a grid, 40 steps of Undo and Redo, flipping, turning, replacing one ink by another, another size. A black-and-white screen offers the grays and shows colors as grays. The first screen shows every picture; hold one to rename, copy, enlarge or delete it (with Undo). Each is a PNG file with its title inside, so any picture program opens it and Almanac Desktop syncs it; PNG files that small put in the folder can be edited too (one with other colors is left as it is, and a copy edited). Save Larger Copy makes one up to 256 x 256 to share. |
| [Melody](apps/melody.pda) | Rust | A piano and a step sequencer. A tune has four parts (lead, chords, bass, drums) in patterns of one bar, A to H, and an order they play in. Steps shows a part as a grid: tap for a note or a whole chord, drag for a longer one, tap it to take it out; drums have rhythms to start from. Piano has two octaves of keys, or drum pads, and Record, which counts a bar in and puts what is played at the nearest steps of the looping pattern. Song puts the patterns in order. Ten sounds of our own, volumes, 40 to 240 beats a minute, three or four beats in a bar, swing, 30 steps of Undo and Redo. With a speaker or headphones every part is heard together (the sound is made first); the beeper gives one tone at a time, so it plays a chord's notes one after another, very fast. Tunes are text files; they can be saved as sound files (WAV) and MIDI files for a computer. |
| [Board Games](apps/boardgames.pda) | Rust | Four traditional games, each keeping its own place: Reversi, Checkers (forced jumps, kings, a draw when nobody gets on), Go (9, 13 or 19 lines, handicap stones, area counting with the dead stones marked for you to check) and Backgammon (both dice played if they can be, hits, bearing off, gammons, a running score). Against the Almanac (Easy, Medium, Hard) or two people on one device. The board shows where you can go; Go's stone follows the pen and is played when it lifts. Undo, up to 40 moves back. |
| [Number Puzzles](apps/numberpuzzles.pda) | Rust | Sudoku (9 x 9 and 6 x 6) and More or Less (5 x 5 and 6 x 6: no boxes, but signs between cells that point at the smaller number), made on the device in three levels. Every puzzle has one answer and can be found by reasoning alone; the same puzzle number gives the same puzzle on every Almanac. Tap a cell and a number, or write or type it; small notes (all of them at once if you like), numbers that clash marked, Check, hints that say why and can write the number in, Undo, how many you have solved. |
| [Mood and Sleep](apps/moodsleep.pda) | Rust | A line a day: how it was (five faces), when you went to bed and got up, how well you slept, things the day had (exercise, late coffee, your own list) and a note. Usual fills in the last weeks' times to start from. Trends shows mood and hours of sleep over 14 days to a year, the averages, and the mood on days with something beside the days without it (five days of each at least; it says what came together, not why). Tap the chart to open a day. A daily reminder if you want one; it rings for four days after the app was last opened. Kept in `log.csv`, which a spreadsheet opens and Almanac Desktop syncs; anyone with the card can read it. |
| [Read Later](apps/readlater.pda) | Rust | Articles saved on a [wallabag](https://wallabag.org/) server (your own, or a hosted one), kept on the card to read without a network: Unread, Starred and Archive, each article as clean text with its site, reading time and the day it was saved, opened where you left it. Archive, star and delete from the article or by holding a row; Add Link... saves a page; other apps send links with Send To. Changes made away from a network are kept and sent at the next Sync, which then brings the unread and starred articles with their text (up to 40) and the newest archived ones. Set up with the server, an API client's ID and secret (wallabag ▸ API clients management) and your name and password; the password is used once and never kept, the secret and the sign-in are sealed with the device's own key. Asks the server only when opened and on Sync. |
| [Home](apps/home.pda) | Rust | Your home from your own [Home Assistant](https://www.home-assistant.io/) server: lights, switches, heating, blinds, locks, fans, media and scenes as tiles, dark when on. A tap switches one; holding one shows its details (brightness, a warmer or colder target, a cover's Open, Stop and Close, Favourite, In the title row). Views: Favourites, All, each of the server's areas, each kind. Set up with the server's address and a long-lived access token (written, or put in `PDA/appdata/home/token.txt` over USB); the token is sealed with the device's own key. Its icon, and up to three entities, can sit in the launcher's title row (and in its folders when the row is full): a tap on one opens Home and switches it. Asks the server only when opened, on Refresh and after a change. |

Today and Power Log need system revision 20 (the read-only summaries: `pda.agenda`, `pda.todos`,
`pda.unread`, `pda.forecast`, `pda.power_history`, `pda.power_source`) and say so on an
older system; Browser and Feeds need revision 29 (the network) and 30 for Save for Reader;
DAV Sync needs revision 31 (the built-in apps' records) and asks once before using them, and
so does Trips when an entry goes to Date Book or To Do (it needs revision 36);
Maps needs revision 32 (the card's maps and GPS tracks) and asks once before reading tracks;
Dictionary, Bible and Transit need revision 32 (reading their own files in parts);
Metronome and Tuner need revision 39 (Tuner asks once before it listens);
Authenticator needs revision 52 (the UTC time);
Home needs revision 67 (tiles) and says so on an older system;
Music needs revision 53 (the music player and downloads to the card), and 74 for its audiobooks (an older system shows none);
Wiki needs revision 46 (reading its files in parts, and how much memory is free);
Tides shows times in the device's time zone from revision 52 (the UTC time), in UTC before;
Medicines needs revision 44 (reminders and background runs); Budget needs revision 63 (Expenses'
records) and asks once before reading them;
From system revision 41 the Find button also looks in Journal, Flashcards, Recipes, Sheets,
Trips and Time Sheet, and opens what it finds there;
Passwords needs revision 21 (the cryptography), Sky revision 20, Flashcards and Cards
revision 19, Journal revision 15 and Tens revision 13.

**Getting a wiki for Wiki:** choose one in Kiwix's library (https://library.kiwix.org, or the
lists at https://download.kiwix.org/zim/), download the `.zim` file on a computer and copy it to
`PDA/appdata/wiki/` on the card (FAT cards take files of up to 4 GB, and the app reads up to 2 GB:
the "mini" and "nopic" kinds of Wikipedia selections fit, such as chemistry, medicine or the top
articles). A wiki's parts unpack to about 2 MB in memory, which the 16 MB device has room for;
on a board with 8 MB of PSRAM some articles say they need more memory. Each wiki keeps its
own licence (Wikipedia's text is CC BY-SA).

**Authenticator's accounts** are `PDA/appdata/authenticator/codes.bin` (format at the top of
`apps/authenticator.pda/src/lib.rs`): `tools/authcodes.py codes.bin` prints them on a computer as
`otpauth://` links for another authenticator, or `--codes` their codes now.

**Passwords' vault** is `PDA/appdata/passwords/vault.bin` on the card; its format is
described at the top of `apps/passwords.pda/main.lua`. `tools/vault.py` opens it on a
computer (`python3 tools/vault.py vault.bin`, `--csv` to export; needs Python's
`cryptography` package). Deleting the app deletes the vault: keep it in your backups.
If the master password is forgotten, nothing can recover the vault.

**Recordings for Bible's Listen:** `tools/getaudio.sh bsb [BOOK...]` downloads the Berean
Standard Bible read by Frederick Surrey from openbible.com (CC0, a chapter a file, about 4 MB
each; give USFM codes such as `JHN PSA` for some books, or none for the whole Bible, 3.9 GB);
`tools/getaudio.sh web` gets eBible.org's World English Bible recording (public domain; so far
Mark and Ephesians only). Copy the folder it makes (`build/audio/BSB`) to `PDA/music/Bible/`.
Other recordings work when their files are named by book and chapter: eBible.org's
`50_EPH_001.mp3`, `Genesis 01.mp3`, `1 Samuel/Chapter 3.mp3`; LibriVox's public-domain King
James files mostly hold several chapters each, so only some of them match.

**Making Bibles for Bible:** `tools/getbibles.sh` downloads the King James Version, the
World English Bible and the Berean Standard Bible (eBible.org's USFM, all public domain),
checks their SHA-256 sums and makes `build/bibles/{kjv,web,bsb}.bible` (5 to 6.5 MB each,
with their search index); copy them to `PDA/appdata/bible/` on the card. `tools/getxrefs.sh`
makes `build/bibles/xref.bin`, the cross-references, from OpenBible.info's data (CC BY
4.0: the Treasury of Scripture Knowledge and others, ranked by readers' votes; credited
in the app); copy it there too. Any other
translation (a folder of USFM files, one a book; or a USX, OSIS, Zefania, VPL or
tab-separated file, a zip, or a folder of them) becomes a `.bible` file with
`tools/mkbible` (`cargo build --release --manifest-path tools/mkbible/Cargo.toml`, then
`mkbible SRC out.bible --title "..." --abbr XYZ --lang xx --copyright "..."`, the options
taken from the file when left out; `mkbible --show FILE "John 3"` and `--find FILE
'words'` check a file, `--usfm SRC` shows the USFM text a source becomes). The format is
described at the top of `crates/bible/src/file.rs`. The KJV is under the Crown's letters
patent in the United Kingdom; "World English Bible" is eBible.org's trademark, for
unchanged copies only.

**Making a map for Maps:** download an OpenStreetMap extract of a town or county (an
`.osm` or `.osm.pbf` file, for example a city from BBBike's extracts or a region from
Geofabrik), turn it into a map file and copy that to `PDA/maps/` on the card:

```sh
python3 tools/mkmap.py town.osm.pbf town.map --title "Town"
python3 tools/mkmap.py county.osm.pbf part.map --bbox 51.70,-1.35,51.80,-1.15  # S,W,N,E
```

It needs only Python 3. Every point is held in memory while it works, so keep to a city-
or county-sized extract (or cut a big one with `--bbox`). The file's format is described
at the top of `tools/mkmap.py`. Directions need a map made by this version of
`mkmap.py` (format version 3, with the roads joined at their junctions, one-way streets
and who may use each road); older map files still open, without directions. Map data is (c) OpenStreetMap contributors, under the Open
Database License: a map you share must say so (Maps' About does on the device).

**File names:** card apps' own files are named with up to 31 letters, digits, `.`, `-` and
`_` (the device's rule for app files): a sheet or recipe copied in with a space or an
accent in its name isn't seen. Sheets and Recipes name their own files that way (`My
plan` is saved as `My_plan.csv`, and shown with spaces).

**Making a dictionary for Dictionary:** download a WordNet in the Global WordNet
Association's XML format (WN-LMF), such as Open English WordNet's release
(`english-wordnet-2024.xml` from https://en-word.net), turn it into a dictionary file and
copy that to `PDA/appdata/dictionary/` on the card (Dictionary makes the folder when it
first runs; deleting the app deletes it):

```sh
python3 tools/mkdict.py english-wordnet-2024.xml english.dict --title English
```

It needs only Python 3; the file's format is described at the top of `tools/mkdict.py`.
Open English WordNet is under CC BY 4.0: the app's About shows the credit stored in the
file.

**Sky's stars** (`apps/sky.pda/stars.lua`) are made by `tools/mkstars.py` from the Yale Bright
Star Catalogue (5th edition, Hoffleit and Warren 1991, freely distributed by the Harvard-Smithsonian
Center for Astrophysics): positions and magnitudes only. The star names and constellation figures in
the tool are our own. The planets follow Paul Schlyter's published method ("How to compute
planetary positions"), written afresh in `astro.lua`; checked against PyEphem to a fraction of a degree.

**Making a timetable for Transit:** download the GTFS file (a zip) of your buses, trains or
ferries, from the agency's own site or through a list such as the Mobility Database
(https://mobilitydatabase.org), turn it into a timetable file and copy that to
`PDA/appdata/transit/` on the card (Transit makes the folder when it first runs; deleting the
app deletes it):

```sh
python3 tools/mktransit.py gtfs.zip mytown.transit --title "My Town"
python3 tools/mktransit.py gtfs.zip part.transit --bbox 51.70,-1.35,51.80,-1.15  # S,W,N,E
python3 tools/mktransit.py gtfs.zip trains.transit --lines "Red,Blue" --to 2027-03-01
```

It needs only Python 3; the file's format is described at the top of `tools/mktransit.py`. A
timetable ends when its feed does (often after a few weeks or months): make a new one then, and
the saved stops are found again by name. Keep to a town or a city: a made-up city of 2,700 stops and
58,000 runs is a 700 KB file; a whole country's feed needs `--bbox`, `--agency` or `--lines`.
Each feed has its own terms: if they ask for a credit, give it with `--credit` (About shows it).

## Installing

Copy an app's folder (for example `apps/today.pda`) into `PDA/apps/` on the device's
memory card, using Almanac Desktop or the card in a card reader.

Browser, Feeds, DAV Sync, Maps, Dictionary, Habits, Sheets, Recipes, Chess, Mines, Mancala, Bible, Trips, Crossword, Time Sheet, Metronome, Tuner, Transit, Authenticator, Music, Wiki, Tides, Medicines, Budget, Workouts, Inventory, Chat, Graph, Outliner, Pixels, Melody, Board Games, Number Puzzles, Mood and Sleep, Home and Read Later are native (Rust): build them first with the Almanac Rust SDK (in `rust/`, with its
`cargo-pda`), then copy `manifest.json`, `icon.pbm` and the built `app.bin`:

```sh
git submodule update --init rust
(cd rust && cargo build -p cargo-pda)  # needs rust/os's sdk/native: tests/run.sh sets it up
rust/target/debug/cargo-pda build --device --manifest-path apps/browser.pda/Cargo.toml
```

## Tests

```sh
git submodule update --init           # the OS, in os/
tests/run.sh                          # builds the simulator from os/ into build/
PDA_SIM_BUILD=../Pico-PDA/build-sim tests/run.sh   # or use an OS checkout's simulator
tests/run.sh --update-refs today      # write a test's pictures again; look at each one
```

Native apps (`apps/*.pda` with a `Cargo.toml`) are built for the simulator first, with
the Rust toolchain (rustup's, in `~/.cargo/bin`, is used when it is there), and the shared
crates in `crates/` run their own unit tests (`cargo test`).
Each `tests/NAME.txt` is a simulator script, run on the device's black-and-white panel
and, with `# themes: both`, in color as well; the pictures it is compared with are in
`tests/ref/`. `tests/data/mkpowerlog.py` makes Power Log's week of test history and
`tools/mkicons.py` draws the icons. Maps' test town is made up:
`tests/data/maps/mkhedgely.py` writes it as `.osm` and `.osm.pbf`, and its map file
`tests/data/maps/device/maps/hedgely.map` is `tools/mkmap.py`'s output (`crates/omap`'s
unit test fails if it is stale). Dictionary's is `tests/data/dict/tiny-wn.xml`, a made-up
wordnet with our own definitions, made into `device/english.dict` (checked by `crates/dict`).
Wiki's are `tests/data/wiki/mkhedgely.py`'s small ZIM files about the same town (zstd and
the new namespaces, xz and the old ones, and clusters not packed) and two xz streams for
`crates/zim`'s own decoder; `ZIM_FILE=/path/to/real.zim cargo test real_file -- --nocapture` in
`crates/zim` reads a real wiki from Kiwix's library too.
Tides' are NOAA's own answers for four stations (Seattle, The Battery, Honolulu, San Diego:
their harmonic constants, datums, and predictions for 18-20 December 2026, in the public
domain), which `crates/tidecalc`'s predictions must match to 3 mm and 90 seconds, and a
made-up harbour written by hand (`tests/data/tides/device/hedgely.tide`).
Transit's are `tests/data/transit/mkhedgely.py`'s made-up buses, train and ferry of the same town,
and a tangle of random lines with the answers of a plain search over every run, which
`crates/timetable`'s planner must agree with.

## License

GNU GPL version 3 or later ([LICENSE](LICENSE)): you may use, change, share and sell it, and who
passes on a changed version shares its source under the same licence. [EXCEPTIONS.md](EXCEPTIONS.md)
adds two permissions: it may be linked with the Pico's Bluetooth and Wi-Fi libraries, and
**apps and plugins you make with it may have any licence**, also closed or paid ones.
Contributions come under the same terms.
The apps here are not covered by the second permission: a changed version of one stays under the
GPL. Data made by others (Bible texts, map and dictionary data, Sky's star catalogue) keeps its own terms.
The Browser contains Duktape (MIT licence, `crates/js/duktape/LICENSE.txt`); Wiki contains a
copy of ruzstd (MIT licence, `crates/zim/ruzstd/LICENSE`, one change described in its `ALMANAC.md`).
Chat contains copies of vodozemac and matrix-pickle (Apache License 2.0, `crates/matrixapi/vodozemac/LICENSE`),
changed to build without std as `crates/matrixapi/vodozemac/ALMANAC.md` describes.
