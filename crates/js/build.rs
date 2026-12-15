//! Compiles Duktape (duktape/duktape.c) into the crate: with the PC's compiler for tests and
//! the simulator, with arm-none-eabi-gcc for the device (no C library: src/libc.rs).
fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    let mut b = cc::Build::new();
    b.file("duktape/duktape.c").file("duktape/almanac_shim.c").include("duktape").warnings(false).opt_level_str("s");
    b.flag_if_supported("-ffunction-sections").flag_if_supported("-fdata-sections");
    b.flag_if_supported("-fno-strict-aliasing");
    if target.starts_with("thumbv8m") {
        // the device: our own C functions (src/libc.rs), newlib's headers only
        b.compiler("arm-none-eabi-gcc")
            .flag("-mcpu=cortex-m33")
            .flag("-mthumb")
            .flag("-mfloat-abi=hard")
            .flag("-mfpu=fpv5-sp-d16")
            .flag("-ffreestanding")
            .flag("-fno-builtin-printf")
            .flag("-fno-common")
            .flag("-fno-builtin")
            .file("duktape/almanac_libc.c");
    }
    b.compile("duktape");
    println!("cargo:rerun-if-changed=duktape/duktape.c");
    println!("cargo:rerun-if-changed=duktape/duk_config.h");
    println!("cargo:rerun-if-changed=duktape/almanac_shim.c");
    println!("cargo:rerun-if-changed=duktape/almanac_libc.c");
    println!("cargo:rerun-if-changed=build.rs");
}
