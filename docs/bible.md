# Bible: design

User's request (2026-12-10): a Bible app in Rust with its texts on the card; the King James
Version, the World English Bible and the Berean Standard Bible to start with, and able to
keep **any other translation a user copies to the device, including ones we have never
seen**.

## What it does

- **Read** a chapter at a time: headings, paragraphs, poetry indents, verse numbers,
  footnotes as links, the words of Jesus in red on colour screens (plain on mono). Prev/Next
  chapter buttons, the up/down buttons scroll, and the place is remembered.
- **Go to** by tapping the title: a list of books (Old Testament, the Deuterocanon when
  the translation has it, New Testament), then a grid of chapters, then optionally a verse.
  A typed reference also works: "jn 3:16", "1 Cor 13", "Ps 23".
- **Translations:** a popup in the title row switches translation and keeps the place.
  **Side by side** shows two translations (the two-sided screen of `pda.h` revision 27;
  one at a time with a toggle on the 240-pixel screen).
- **Search** for words or a "quoted phrase" across the whole Bible, a testament or a book;
  results show the reference and the verse, newest search kept; accents and case ignored.
- **Tap a verse number** for its menu: Bookmark, Highlight (three marks: in mono an
  underline, a box and a dotted underline; on colour screens yellow, green and blue),
  Note, Copy, Compare (this verse in every translation on the card), Cross-references.
- **Notes, bookmarks and highlights** are plain text files (below), so they survive
  changing translation and could be synced by Desktop later.
- **Reading plans:** the whole Bible in a year, the New Testament in 90 days, Psalms and
  Proverbs in a month; today's reading, ticked off by day. A user's own plan is a text
  file. A verse of the day, from a list in the app.
- **Cross-references** from OpenBible.info's data (the Treasury of Scripture Knowledge
  and others, ranked by readers' votes; CC BY 4.0, credited in the app; user's choice
  2026-12-10).
- **The app's own text** in the user's language through the OS's string files (`pda.h`
  revision 33, `os/docs/unicode.md`); English first.

## The translations

Shipped with the app, all public domain:

| Translation | Source | Notes |
|---|---|---|
| King James Version (1769) | eBible.org USFM (`eng-kjv`), with Strong's numbers | Public domain except in the **United Kingdom**, where the Crown's letters patent still apply (Cambridge University Press holds them). Selling devices there with it preloaded needs care: tracked in `os/docs/licensing.md` |
| World English Bible | eBible.org USFM (`engwebp`) | Public domain; "World English Bible" is eBible.org's trademark, so only unchanged copies may use the name. We don't change the text |
| Berean Standard Bible | berean.bible / eBible.org USFM (`engbsb`) | Public domain since 2023 |

The source files are not kept in this repo (each is several MB and the project drive is
short of space): `tools/getbibles.sh` downloads them and checks their SHA-256 sums, and
`tools/mkbible` (below) converts them. The tests use a few chapters cut from each, in
`tests/data/bible/`.

### Any other translation

A user copies a translation file into the card's `PDA/appdata/bible/import/`. On the next
start the app offers to add it, converts it on the device with a progress bar (once:
about half a minute for a whole Bible), and moves the original into `import/done/`.
Formats read:

- **USFM**: a folder of `.usfm`/`.sfm` files or the `.zip` eBible.org gives out. The most
  common source format, used by translators and by eBible.org for over 1,000
  translations.
- **OSIS XML** (CrossWire and many Bible societies).
- **Zefania XML**, a common download format.
- **USX** (the XML form of USFM; Digital Bible Library).
- **VPL**, one verse a line: `GEN 1:1 In the beginning...` (eBible.org), and simple
  tab-separated files (`Book<TAB>Chapter<TAB>Verse<TAB>Text`) such as a spreadsheet makes.

Nothing about a translation is assumed:

- **Books** are identified by the USFM book codes (`GEN`, `TOB`, `1MA`, `REV`, ...); a book
  the app has never heard of is kept, with the name the file gives it, after the books it
  knows. The names shown are the file's own (`\h`, `\toc2`, OSIS's titles), so a German
  Bible's list says "1. Mose". If a file has no names, the app uses English ones.
- **Verse numbers** are labels, not just numbers: verse ranges (`4-5`), parts (`12a`) and
  missing verses are kept as the file has them. Translations that number verses
  differently (the Psalms' titles, Malachi 4, the Septuagint's Psalms) still line up
  side by side wherever their labels agree; a mapping between versification systems can
  come later.
- **Language and script:** the text is stored as UTF-8 whatever the language, with the
  language tag from the file (or asked on import) and the writing direction. What the
  screen can draw depends on the OS's fonts (Latin now, Greek and Cyrillic next,
  right-to-left later); letters not drawn yet show without their accents or as boxes,
  and get better with each OS update without converting the file again.
- **Title, abbreviation, copyright and source** come from the file when given, and can be
  edited on import. A translation's copyright line is shown under its name. Whether a
  user may copy a copyrighted translation is the user's business; the app ships only
  public-domain ones.

## Files

The card's `PDA/appdata/bible/`:

- `*.bible`: converted translations (below).
- `import/`: files waiting to be added; `import/done/` the originals once added.
- `marks.txt`: bookmarks and highlights, one a line, by book code and verse label, so
  they work in every translation:
  `2026-12-10 JHN 3:16 bookmark` · `2026-12-10 PSA 23:1-6 highlight 1`.
- `notes/<BOOK>.md`: notes as Markdown, a heading per verse (`## 3:16`), readable and
  editable on a computer.
- `plans/*.txt`: reading plans, a day a line (`1 GEN 1-3; MAT 1`); `plans/progress.txt`.
  (Built: `plan-NAME.txt` and `plan.txt`, no subfolders; the verse-of-the-day list is
  in the code, not `votd.txt`.)
- `state.txt`: the translations shown, the place, the last search.
- `xref.bin`: the cross-references; `votd.txt`: the verse-of-the-day list.

### The `.bible` file ("ALBIB", version 1)

One translation, read in parts with `fs::read_at` like the Dictionary's file. All numbers
are little-endian; varint is 7 bits a byte, low first.

- **Header** (128 bytes): `ALBIB\0`, u16 version, u32 flags (bit 0 Strong's numbers, bit 1
  red letters, bit 2 right-to-left, bit 3 italics), and offsets and lengths of the sections below.
- **About:** `key=value` lines in UTF-8: `title`, `abbr`, `lang`, `copyright`, `source`,
  `converted` (date and app version).
- **Books:** per book: the USFM code, its names (long, short, abbreviation), its chapter
  count and the index of its first chapter.
- **Chapters:** per chapter: the offset and length of its text, its verse count and the
  index of its first verse.
- **Verses:** per verse: its label (most are just numbers, stored as one byte) and its
  offset in the chapter's text, so a verse is found without reading the whole chapter.
- **Text:** each chapter in a small markup of its own: paragraph, poetry level, heading,
  verse start, red-letter start/end, italic start/end (the KJV's supplied words, USFM
  `\add`, OSIS `transChange type="added"`), footnote marks (the notes in their own section), and
  Strong's numbers as a parallel list where the source has them. Uncompressed (a whole
  Bible is about 4.5 MB; cards are measured in GB), so a chapter is one read.
- **Search index:** every word, lower-cased and without accents, in order, with the
  verses it is in (varint differences of verse numbers across the whole book list),
  in blocks of 64 words found by a small index, as in the Dictionary. A phrase is
  found by the rarest of its words and checked against the verse text.

The format is the app's own: a change needs a new version number, and version 1 keeps
being read. (Italics, 2026-12-16, were added inside version 1: two control bytes that
earlier readers already skip, and a flag. Files made before then show no italics until
they are made again, on the PC with `tools/mkbible` or by importing again.)

## Code

- `crates/bible` (no device calls, tested on the PC): the format's reader and **writer**,
  the source parsers (USFM, OSIS, Zefania, USX, VPL/tab), the reference parser ("1 Cor
  13:4-7" in English and in the translation's own book names), search, the marks and
  notes files, plans. A small inflate for zipped imports (our own, or `miniz_oxide`,
  MIT/Apache, if it fits better).
- `tools/mkbible`: a PC program built from the same crate, so the PC and the device write
  identical files: `mkbible eng-kjv_usfm.zip kjv.bible --abbr KJV`.
- `apps/bible.pda`: the app.
- **Converting on the device** within the app heap (1.5 MB on the 8 MB build): the
  text is written as it is parsed; the search index is built in passes over the alphabet,
  each kept under about 256 KB, then joined.

## Build order

1. `crates/bible`: the format, USFM, the writer; `tools/mkbible`; the three translations
   converted and checked (verse counts against eBible.org's).
2. The app: reading, Go to, translations, the remembered place.
3. Search.
4. Verse menu: bookmarks, highlights, notes, copy, compare.
5. Importing on the device: USFM folders and zips, then OSIS, Zefania, USX, VPL/tab.
6. Side by side, cross-references, reading plans, verse of the day.
7. Later: Strong's numbers with a Hebrew and Greek lexicon (needs the OS's Greek fonts
   and Hebrew right-to-left), audio Bibles, a mapping between versification systems.

## Built so far (2026-12-10, imports finished 2026-12-11)

Steps 1 to 6 are done in the simulator (untested on hardware):

- `crates/bible`: the format (reader and writer, `file.rs`), USFM (`usfm.rs`), the search
  index (`search.rs`), typed references (`refs.rs`), chapters as text-view Markdown
  (`render.rs`); `tools/mkbible` and `tools/getbibles.sh`. All three translations
  convert with every `\v` of the sources kept: KJV with the Apocrypha 80 books, 1,362
  chapters, 36,822 verses; WEB 66 / 1,189 / 31,103; BSB 66 / 1,189 / 31,086 (BSB leaves
  out the verses modern texts bracket). Files are 5.2 to 6.5 MB, of which the index is
  0.8 to 1 MB; the longest chapter shown, Psalm 119, is about 16 KB of a text view's 32.
- The app (`apps/bible.pda`): reading with Prev/Next and the buttons, footnotes on a tap,
  Go To (typed, or books then chapters), the translation popup keeping the place, the
  place and last search kept in `state.txt`, Search with a scope, a verse number's menu
  (Bookmark, Highlight, Note, Copy, Compare), the Bookmarks screen (bookmarks,
  highlights and notes; a tap opens the verse), Copy Chapter, Find in Chapter, About.
  From `pda.h` revision 35 (2026-12-10, asked for and approved): verse numbers small and
  raised, poetry indented with its wrapped lines hanging and stanzas apart, the words of
  Jesus red on colour screens, highlights as yellow/green/blue (underline/box/dotted in
  mono), a small "note" link after a verse with a note. Test `tests/bible.txt` (and
  `tests/bible.post` for the files).
- **Importing on the device** (Options ▸ Import Translation..., or the Import button when
  there is no Bible yet): USFM files (`.usfm`, `.sfm`, `.ptx`) or zips of them (stored
  or deflated, such as eBible.org's `*_usfm.zip`) in the app's folder become a `.bible`
  file named by the abbreviation asked for; the sources can be removed after.
  `crates/bible/src/convert.rs` does it a step at a time with a progress box (Cancel
  works): a zipped book is inflated to a working file (`inflate.rs`, our own, streamed
  with a 32 KB window; `zip.rs`), each book is read a few chapters at a time
  (`usfm::Parser`), verse records, text and index blocks are appended to working files
  (`conv-*.tmp`) with revision 36's calls, and the index is built in passes by a word's
  first byte so its lists fit the heap. `make` on the PC runs the same code, so the PC
  and the device write the same bytes (checked: the KJV, WEB and BSB zips imported as
  `make` writes them, `crates/bible/tests/import.rs` with `BIBLE_ZIP`). Measured on the
  PC (`tests/memory.rs`): the heap peaks under 800 KB with the app's 640 KB index budget,
  under 370 KB while reading books; about 1,000-1,400 steps a translation. Options ▸
  Delete Translation... removes one (marks and notes stay). Test `tests/bibleimport.txt`.
- **Other formats** (2026-12-11): USX files (`.usx`, or a DBL bundle's zip), OSIS XML,
  Zefania XML, VPL text (`GEN 1:1 ...`, `*_vpl.txt`) or its XML (`*_vpl.xml`), and
  tab-separated files (`Book<TAB>Chapter<TAB>Verse<TAB>Text`), as files or in zips. Each
  is turned into USFM text as it is read (`formats.rs`, `xml.rs`: our own streaming XML
  reader; `emit.rs`; `osis.rs`, `zefania.rs`, `usx.rs`, `vpl.rs`) into the working file
  `conv-usfm.tmp`, and its books are then read from there by the same parser and writer
  as USFM, so nothing else changed. A zipped whole-Bible file is inflated a piece at a
  time (`inflate::Stream`, which can stop inside a deflate block: eBible.org's VPL zip
  has 250 KB blocks). When a folder or zip holds a translation in several forms, one is
  taken: USFM, then USX, OSIS, Zefania, VPL's XML, VPL, tab-separated (eBible.org's VPL
  zip has text, XML and SQL). The title, abbreviation, language and copyright are taken
  from an OSIS header, Zefania's `INFORMATION` or a DBL `metadata.xml` and offered on
  import (the file's name otherwise). Books are found by USFM code, OSIS name, Zefania
  number (1-66; past those by name), English name or abbreviation, or eBible.org's VPL
  codes (`JOH`, `1JO`, `SOL` ...); others are kept as `X..` codes with the file's names.
  Kept from OSIS: paragraphs (also `milestone x-p`), poetry (`l level`), headings,
  psalm titles, major sections (`p type="x-ms"`), the words of Jesus (container or
  milestone `q who="Jesus"`), footnotes, and a book's names from its `title type="main"`
  (several joined, as the OEB has) or `x-usfm-h`/`toc` milestones (a long title alone
  gives a known book its English short name). Zefania and VPL have no paragraphs: a
  verse a line; Zefania's red `STYLE` is red letters. A Latin-1 / Windows-1252 file is
  read when its declaration says so; UTF-16 isn't.
  Checked against whole files (`tools/getformats.sh` downloads them, all public domain):
  the KJV in CrossWire-style OSIS, in Zefania (KJV+) and as eBible.org's VPL text and XML
  have the same chapters and verse numbers as eBible.org's USFM (the OSIS has the
  Apocrypha's Letter of Jeremiah as its own book, where eBible.org has it as Baruch 6);
  the OEB (OSIS, with notes) and the Russian Synodal (Zefania) import whole. Heap at
  most 820 KB on the PC (`tests/memory.rs` with `BIBLE_ZIP=` any of them). Tests:
  `crates/bible/tests/formats.rs` on cuts of those files (`tests/data/bible/{osis,
  zefania,zefania-ru,vpl}`), `tests/import.rs`'s `usx_as_usfm` (USX made from the test
  USFM by usfm-grammar 3.2.3 imports to the same bytes), `tests/bibleimportzef.txt`.
- **The search index's passes** adapt (2026-12-11): a pass whose word lists outgrow the
  budget is split at its middle word and started again, so a language with many word
  forms (Russian took 6.4 MB before) stays in the heap; passes are bounded by word
  prefixes, not first bytes. The file made is the same however the passes fall.
- `tools/mkbible SRC OUT.bible` takes any of these formats (a file, a zip or a folder)
  through the device's importer; `mkbible --usfm SRC` prints the USFM text a source
  becomes.
- **Today** (Bible ▸ Today...): the verse of the day (258 references in
  `crates/bible/src/plans.rs`, one a day in turn; the next one the translation has if
  it lacks today's) and the reading plan's day, its readings as links, < >, Done/Undo,
  Plan... to choose: the Bible in a year (both testaments a day), the New Testament in
  90 days, Psalms and Proverbs in a month, all made from the translation's own chapters,
  or the user's `plan-NAME.txt` (a day a line, `# Title` first). Progress in `plan.txt`.
- **Side by side** (Options ▸ Side by Side...): from 320 pixels wide two text views;
  narrower, each verse followed by the second translation's, indented (no headings,
  notes, red letters or highlights in that view). Test `tests/biblewide.txt` (ls032).
- **Cross-references** (a verse's menu ▸ Cross-References): up to 20 a verse, the most
  voted first, each with its verse's first words in the translation shown; a tap opens
  it, Back returns to the verse. The list ends with the data's source and licence (CC BY
  4.0 asks for the credit). `xref.bin` in the app's folder, made on a PC by
  `tools/getxrefs.sh` (it downloads OpenBible.info's `cross-references.zip`, checks its
  SHA-256 and runs `mkbible --xref`): 29,321 verses, 307,824 references, 2 MB; read by
  a binary search of its index (`crates/bible/src/xref.rs`, the format there). The tests
  use a 20 KB cut (`tests/data/bible/xref/`, `--only`). References with no votes or
  fewer are left out.

Where it differs from the plan above, and why:

- **Notes are `notes-BOOK.md`** in the app's folder, not `notes/BOOK.md`: card apps'
  folders have no subfolders. A highlighted verse's words are black on its colour (red
  on green or blue is hard to read).
- On systems before revision 35 chapters are shown as before: verse numbers as plain
  links, poetry lines as paragraphs, no colour or highlights.
- **Book names on screen are the short ones** (`\toc2`): the KJV's long names are like
  "THE GOSPEL ACCORDING TO ST. JOHN".
- **The header** stores counts for books, chapters and verses and lengths for the rest;
  books' names follow their records in the books section. **Search** splits words at
  apostrophes ("LORD's" is found by "lord").
- **Strong's numbers** are dropped (flag bit 0 stays clear) until step 7.
- **Converting on the device** uses revision 36's `pda_file_append` and
  `pda_file_rename` (approved 2026-12-10): a 6 MB translation is written in parts from
  the 1.5 MB app heap. **Sources go in the app's folder itself**, not an `import/`
  folder (no subfolders); a zip's own folders are fine.
- Verse ranges longer than 255 verses lose their end (no translation has one).

## Listening (Bible 1.2, 2026-12-18)

Recordings are played by the system's player (`pda.h` revision 53), so they go on with the
app closed. They live in the card's `PDA/music/Bible/`, a folder each (BSB, WEB, ...), and
`crates/bible/src/audio.rs` matches each file to a chapter by its name: the first part that
names a book (USFM code, name, abbreviation or a common spelling such as "Tts" or "Psalm"),
then the first number after it. Listen ▸ Play This Chapter queues the chapter and those after
it in the recording (up to the player's 1,000); the page follows while the chapter screen
shows. The recording chosen is `audio` in `state.txt`.

Free recordings checked 2026-12-18: the BSB read by Frederick Surrey (openbible.com, CC0, all
1,189 chapters, `tools/getaudio.sh bsb`), the WEB (eBible.org, public domain, Mark and
Ephesians only so far), LibriVox's KJV (public domain in the USA; most files hold several
chapters, so they don't match a chapter each). No recording is shipped or fetched by the app.

## Open questions for later

- Whether reading plans should show in Today (needs a way for card apps to give Today a
  line; not in `pda.h` yet).
- Whether Desktop should sync `marks.txt` and `notes/` (they are plain files, so it can).
