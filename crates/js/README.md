# js: JavaScript for the Browser

Duktape 2.7.0 (MIT licence, <https://duktape.org>, `duktape/LICENSE.txt` and `AUTHORS.rst`) and
our own page model over `webtext`'s tree. Used by the Browser when scripts are on.

## Duktape's files

`duktape/duktape.c`, `duktape.h` and `duk_config.h` are the release's prebuilt `src/` from
`duktape-2.7.0.tar.xz` (GitHub release v2.7.0, SHA-256
`90f8d2fa8b5567c6899830ddef2c03f3c27960b11aca222fa17aa7ac613c2890`). Its `configure.py` needs
Python 2, so instead of a new configuration `duk_config.h` has our overrides added near its end
(the block starting "Almanac: our overrides"), only options that leave the built-in tables as
generated:

- the clock and time zone from the app (`almanac_js_now_ms`, `almanac_js_tz_offset`), no
  `gettimeofday`, `strftime` or `strptime`;
- `DUK_USE_EXEC_TIMEOUT_CHECK` (`almanac_js_timed_out`): a script running past `RUN_MS` stops
  with a RangeError;
- a fatal handler, smaller code, HTML comments in scripts, no JX/JC or debugger.

To move to a newer Duktape, copy its `src/` files and add the same block again.

## Our files

- `duktape/almanac_shim.c`: Duktape's API with plain C types for `src/lib.rs` (`duk_int_t`'s
  size differs between the PC and the device, and much of the API is macros).
- `duktape/almanac_libc.c`, the device only (native apps have no C library there): `strlen`,
  `strcmp`, `strncmp`, `snprintf`/`sprintf`/`vsnprintf` for the formats Duktape uses (no
  floating point), `setjmp`/`longjmp` for the Cortex-M33 with its FPU, and `malloc`/`realloc`/
  `free` handed to Rust. `memcpy` and friends come from Rust's compiler_builtins; the maths
  functions from the `libm` crate (`src/libc.rs`). The simulator's build uses the PC's C library.
  A RISC-V build would need its own `setjmp`/`longjmp`.
- `src/prelude.js`: `document`, elements, text nodes, events (bubbling, `preventDefault`, inline
  `onclick=""`), `style` and `classList` on the style and class attributes, `innerHTML`,
  `querySelector` (webtext's CSS selectors), timers, `location`, `history`, `console`,
  `localStorage` (for the page only), `alert`/`confirm`/`prompt`, `matchMedia`, `atob`/`btoa`.
  ES5, Duktape's language.
- `src/lib.rs`: the engine, the natives behind the prelude, the allocator (scripts get
  `JS_HEAP_MAX` bytes), running a page's scripts in order with `document.write`.

`cargo test` here runs the tests (`src/tests.rs`) with the PC's compiler; the device build is
checked by building the Browser with `cargo pda build --device`.
