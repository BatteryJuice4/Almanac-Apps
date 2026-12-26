# vodozemac and matrix-pickle in the Almanac's Chat

Copies of [vodozemac](https://github.com/matrix-org/vodozemac) 0.12.0 and
[matrix-pickle](https://github.com/matrix-org/matrix-pickle) 0.2.3 with its derive macro, all by the
Matrix.org Foundation and Damir Jelić, under the Apache License 2.0 (`LICENSE` in each folder). Chat uses
them for encrypted Matrix rooms (Olm and Megolm). Copied 2026-12-25 and changed so they build for the
device, which has no operating system (`no_std` with `alloc`); every changed file says so in its first line.

## What was changed

- **No std.** `#![no_std]` with `extern crate alloc`; `std::fmt`, `str`, `ops`, `cmp`, `error` became
  `core::`; each file takes `String`, `Vec`, `Box`, `format!` and `vec!` from `alloc` (`alloc_prelude` in
  `lib.rs`); dependencies are used without their `std` features.
- **matrix-pickle's input and output:** its own small `Read`, `Write` and `Cursor` (`matrix-pickle/src/io.rs`)
  instead of `std::io`'s; the derive macro writes those; `DecodeError::IO` holds `IoError`.
- **Random numbers** (`src/rng.rs`, new): where vodozemac called `rand::rng()` (thread_rng, which needs an
  OS), it uses a source the app gives once with `vodozemac::set_random_source()` (Chat passes the device's
  `pda_random_bytes`). On a PC with no source given, getrandom asks the PC's OS. With no source on the
  device it stops rather than make a weak key. The dehydrated-device nonce comes from the same source.
  `vodozemac::random_bytes()` hands the same source to the app (Chat's secret storage).
- **HashMap became BTreeMap** (no HashMap without std): `Account::one_time_keys()` and `fallback_key()`
  return `BTreeMap`; `Curve25519PublicKey` is ordered by its bytes for that.
- **The HPKE channel was left out** (signing in by QR code, MSC4108: Chat does not do it, and it made keys
  through getrandom itself); its check code moved to `src/check_code.rs`, which ECIES uses.
- **base64's DecodeError** is no `Error` without std, so its `From` conversions are written out instead of
  thiserror's `#[from]`.
- Left out: fuzzing corpus and targets, benchmarks, CI files; `run_corpus` does nothing without its corpus.

## Checked

`cargo test -p vodozemac` (in `crates/matrixapi`, `CMAKE_POLICY_VERSION_MINIMUM=3.5` for libolm's old
CMake file): 145 tests and 10 doc examples, among them vodozemac's own checks against **libolm** (the C
library, through olm-rs at the revision vodozemac names): sessions, group sessions, pickles and SAS work
both ways between the copy and libolm. `cargo build -p vodozemac --target thumbv8m.main-none-eabihf` builds
for the device. matrix-pickle: `cargo test -p matrix-pickle`, 13 tests.
