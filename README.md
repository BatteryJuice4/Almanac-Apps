# Almanac Apps

Apps for the Almanac handheld that are installed from the memory card, rather than built
into its firmware. Each one is a `.pda` package (a folder) that uses only the public app
API, `pda.h` and its Lua bindings.

| App | Language | What it does |
|---|---|---|
| [Today](apps/today.pda) | Lua | The day at a glance: the weather from Weather's last forecast (with any alert), the day's events, to-dos that are due, unread messages and the battery. Preferences: the weather on or off, 1 to 3 days of agenda, undated to-dos, the footer. |
| [Sky](apps/sky.pda) | Lua | The sun and the moon for a day at the home city or the GPS module's position: sunrise, sunset, dawn, dusk, daylight and its change, a bar of the day's light, the moon's phase (drawn), rise and set, and the next full and new moons. Low-precision Astronomical Almanac formulas (`astro.lua`): the sun within a minute or two, the moon a few minutes. |
| [Cards](apps/cards.pda) | Lua | Patience games played with the stylus: Solitaire (turn one or three) and Spider (one, two or four suits). Tap a card, then where it goes; tap it again to send it home. Numbered deals (play a deal again), undo, the game kept when you leave, won/played counts. Our own card faces. |
| [Tens](apps/tens.pda) | Lua | An original number puzzle: drag through neighbouring digits that add up to ten to clear them; the cells above fall. A path of n cells scores n x n, clearing the board doubles the score. Numbered deals, undo, hint, best score. |
| [Flashcards](apps/flashcards.pda) | Lua | Decks of question-and-answer cards studied with Leitner boxes (a known card comes back after 1, 2, 4, 8, then 16 days; a missed one today). A few new cards a day (Preferences), cards made on the device, decks copied in as `.tsv` files (Anki's plain-text export works), an example deck to start. |
| [Journal](apps/journal.pda) | Lua | A page for every day with a mood (stars): back and forward a day, a calendar marking the days with pages, Find across all pages. Each page is a Markdown file, `PDA/appdata/journal/2026-12-09.md`, readable on a computer. |
| [Passwords](apps/passwords.pda) | Lua | A password keeper: titles, user names, passwords, web sites and notes in one vault encrypted with AES-256-GCM under a master password (PBKDF2). Search, copy (a password leaves the clipboard after a minute), a password generator, Change Password. Leaving the app locks it. |
| [Power Log](apps/powerlog.pda) | Lua | The battery now and an estimate of the time left; a chart of the last day or week; time on and off, wakes (by you, alarms, or the system for mail and weather) and charges; the power events, newest first. |

Today and Power Log need system revision 20 (the read-only summaries: `pda.agenda`, `pda.todos`,
`pda.unread`, `pda.forecast`, `pda.power_history`, `pda.power_source`) and say so on an
older system; Passwords needs revision 21 (the cryptography), Sky revision 20, Flashcards and Cards
revision 19, Journal revision 15 and Tens revision 13.

**Passwords' vault** is `PDA/appdata/passwords/vault.bin` on the card; its format is
described at the top of `apps/passwords.pda/main.lua`. `tools/vault.py` opens it on a
computer (`python3 tools/vault.py vault.bin`, `--csv` to export; needs Python's
`cryptography` package). Deleting the app deletes the vault: keep it in your backups.
If the master password is forgotten, nothing can recover the vault.

## Installing

Copy an app's folder (for example `apps/today.pda`) into `PDA/apps/` on the device's
memory card, using Almanac Desktop or the card in a card reader.

## Tests

```sh
git submodule update --init           # the OS, in os/
tests/run.sh                          # builds the simulator from os/ into build/
PDA_SIM_BUILD=../Pico-PDA/build-sim tests/run.sh   # or use an OS checkout's simulator
tests/run.sh --update-refs today      # write a test's pictures again; look at each one
```

Each `tests/NAME.txt` is a simulator script, run on the device's black-and-white panel
and, with `# themes: both`, in color as well; the pictures it is compared with are in
`tests/ref/`. `tests/data/mkpowerlog.py` makes Power Log's week of test history and
`tools/mkicons.py` draws the icons.

## License

MIT, see [LICENSE](LICENSE).
