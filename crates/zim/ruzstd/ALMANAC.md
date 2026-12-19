# ruzstd in the Almanac's Wiki

A copy of [ruzstd](https://github.com/KillingSpark/zstd-rs) 0.9.1 (MIT, `LICENSE`), the
zstd decoder `crates/zim` unpacks clusters with. Its tests, benches, examples and the
dictionary builder are left out.

One change, in `src/decoding/frame_decoder.rs`: the window is the frame's content size when
that is smaller than the window the frame declares (RFC 8878 allows a decoder this). Kiwix's
files declare 8 MB windows for clusters of 2 MB, and ruzstd reserves the whole window at the
start, more than the device's app heap holds.
