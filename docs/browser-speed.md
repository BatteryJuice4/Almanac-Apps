# The Browser's speed and memory

Measured 2026-12-16 in the simulator at the device's speed (`tests/speed/browser.sh`; Rev 1's
estimate, `../os/docs/speed.md`). The page is made up by `tests/speed/mkpages.py`: an
encyclopedia-like article of 172 KB (5,251 elements and texts, about 2,000 links, tables,
300 references), a 47 KB style sheet and a small script. Network time is not counted.
Untested on hardware.

## Speed (processor, estimated ms on Rev 1)

| What | Processor | Display |
|---|---|---|
| The page with its styles | about 200 | 80 |
| Article View | about 125 | 80 |
| With its script (Duktape) | about 370 | 160 |
| Plain (styles off) | 20 | 40 |
| Scrolling a screen | 0 | 0 |

Fast enough: a page shows in well under half a second once it has come.

## Memory

The device's apps share one heap: 1.5 MB on the 8 MB boards (Rev 0, the Pico Plus 2 W),
4 MB on Rev 1 (`../os/firmware/hal/psram_sizes.h`). In the simulator a Rust app's own
memory is counted by the SDK (`pda__heap`) and logged by the script command `memory`.

| What | Most at once |
|---|---|
| The page with its styles | 2.2 MB (2.6 MB before 2026-12-16's changes) |
| With its script | 3.1 MB |
| The system's buffer for the answer | 415 KB (freed once read) |

By stage (`crates/webtext/tests/memory.rs`, `cargo test --release --test memory -- --nocapture`):
the tree 711 KB (most 976 KB while parsing), the style sheet 320 KB, the computed styles
328 KB, the text 190 KB; the page's bytes and their decoded copy 340 KB.

2026-12-16's changes: the tree gives back its lists' spare room and turns runs of spaces
between elements into one (`Dom::compact`), its node list is sized from a count of the
page's tags; a style rule's selectors share one list of declarations, and selectors that
can never match (`:hover`...) are not kept. Together a third less.

**Big pages on the 8 MB boards:** before building a tree the Browser asks for a block of
13 times the page's size (18 with scripts) and gives it back (`room_for`: Rust's
`try_reserve`, which pda_malloc can refuse without stopping the app). If it cannot have
it, the page is read as it goes, without styles or scripts (about 3 times its size), and
the status line says "Big page: plain". The simulator's heap is the PC's, so this path is
only checked on the device.

Ideas, not done: smaller nodes (tags shared, `u32` links), keeping only the attributes the
converter and the styles use when scripts are off, freeing the page's bytes before the
tree is built, and an OS call for the memory left (a `pda.h` change: to ask the user).

## A graphical browser's layout (an experiment, 2026-12-16)

`crates/layout`, used by no app, lays the same page out graphically: every CSS declaration
(`Sheet::keeping_all`, `css::declared`), inherited fonts and spacing, block boxes with
margins, borders, padding and widths, inline text broken into lines with a proportional
font's widths, tables as rows of equal cells; no floats, positioning, flex or grid, no
drawing. `crates/layout/tests/bench.rs` (`cargo test --release --test bench -- --nocapture`)
measures it on this PC; the device's figure is this PC's times the simulator's slowness
(`speed show`: Rev 1 at 150 MHz 5.4x, at 300 MHz 2.7x; estimates).

| On the 172 KB page, 240 px wide | This PC | Rev 1, 150 MHz | 300 MHz | Memory at most |
|---|---|---|---|---|
| As text (the Browser today) | 22 ms | about 120 ms | about 60 ms | 1.75 MB |
| Laid out: tree, all rules, styles, boxes | 34 ms | about 185 ms | about 90 ms | 2.2 MB |
| The layout alone | 24 ms | about 130 ms | about 65 ms | 0.9 MB |

The page makes 1,957 boxes, 4,848 lines and 94,000 letters, 370 screens tall; a screen
holds about 14 runs of text, so drawing one is small work.

What it says for the chip choice: laying out a big page is affordable even at 150 MHz
(a fifth of a second, done once per page and again when a script changes it). Memory is
what limits: 2.2 MB for this page before any picture, over the 8 MB boards' 1.5 MB heap,
within Rev 1's 4 MB. Pictures decoded for a 240 px screen are small in one bit a pixel
(7 KB a screenful) but their files must be fetched and decoded; scripts that change the
page make it lay out again. A graphical browser looks possible on a 16 MB board; on 8 MB
only with smaller pages.
