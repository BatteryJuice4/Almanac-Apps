//! The maths functions Duktape calls on the device (no C library there): the libm crate's.
use libm as m;

macro_rules! f1 {
    ($($name:ident),*) => {$(
        #[no_mangle]
        pub extern "C" fn $name(x: f64) -> f64 {
            m::$name(x)
        }
    )*};
}
macro_rules! f2 {
    ($($name:ident),*) => {$(
        #[no_mangle]
        pub extern "C" fn $name(x: f64, y: f64) -> f64 {
            m::$name(x, y)
        }
    )*};
}

f1!(acos, asin, atan, cbrt, ceil, cos, exp, fabs, floor, log, log10, sin, sqrt, tan, trunc);
f2!(atan2, fmod, pow);
