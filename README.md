# Almanac Apps

Apps for the Almanac handheld that are installed from the memory card, rather than built
into its firmware. Each one is a `.pda` package (a folder) that uses only the public app
API, `pda.h` and its Lua bindings.

| App | Language | What it does |
|---|---|---|
| [Today](apps/today.pda) | Lua | The day at a glance: the weather from Weather's last forecast (with any alert), the day's events, to-dos that are due, unread messages and the battery. Preferences: the weather on or off, 1 to 3 days of agenda, undated to-dos, the footer. |
| [Power Log](apps/powerlog.pda) | Lua | The battery now and an estimate of the time left; a chart of the last day or week; time on and off, wakes (by you, alarms, or the system for mail and weather) and charges; the power events, newest first. |

Both need system revision 20 (the read-only summaries: `pda.agenda`, `pda.todos`,
`pda.unread`, `pda.forecast`, `pda.power_history`, `pda.power_source`) and say so on an
older system.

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
