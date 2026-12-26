// Licensed under the Apache License, Version 2.0 (see LICENSE). Added for the Almanac's copy.
//
// Random numbers for keys, without std: rand's thread_rng() needs an operating system. On the
// device the app gives the source once, before making any key: set_random_source() with the
// OS's own (pda_random_bytes: a DRBG reseeded from the hardware on every call). On a PC
// (tests) getrandom asks the PC's OS when no source was given.

use core::convert::Infallible;
use core::sync::atomic::{AtomicUsize, Ordering};

use rand::{TryCryptoRng, TryRng};

/// The app's source as an address (0: none given yet).
static SOURCE: AtomicUsize = AtomicUsize::new(0);

/// Gives vodozemac its random numbers: `fill` fills the buffer from a cryptographically secure
/// source and returns true, or false if it could not (then vodozemac stops rather than make a
/// weak key). Call it before anything that makes keys; the last call counts.
pub fn set_random_source(fill: fn(&mut [u8]) -> bool) {
    SOURCE.store(fill as usize, Ordering::Release);
}

fn source() -> Option<fn(&mut [u8]) -> bool> {
    let p = SOURCE.load(Ordering::Acquire);
    if p == 0 {
        return None;
    }
    // SAFETY: SOURCE only ever holds 0 or a `fn(&mut [u8]) -> bool` stored above; function
    // pointers and usize have the same size on every target Rust supports.
    #[allow(unsafe_code, reason = "the one way to keep a fn pointer in an atomic static")]
    let f = unsafe { core::mem::transmute::<usize, fn(&mut [u8]) -> bool>(p) };
    Some(f)
}

/// Random bytes from the same source, for the app's own keys and IVs (secret storage).
pub fn random_bytes(dst: &mut [u8]) {
    fill(dst);
}

#[allow(clippy::panic, reason = "keys made without randomness would be worse than stopping")]
fn fill(dst: &mut [u8]) {
    let ok = match source() {
        Some(f) => f(dst),
        #[cfg(not(target_os = "none"))]
        None => getrandom::fill(dst).is_ok(),
        #[cfg(target_os = "none")]
        None => false,
    };
    // Like ThreadRng, which panics when the OS has none: never go on with weak keys.
    if !ok {
        panic!("vodozemac: no random numbers (set_random_source not called?)");
    }
}

/// A cryptographically secure source, as rand's ThreadRng was here.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DeviceRng;

/// The source; called where vodozemac called `rand::rng()`.
pub(crate) fn rng() -> DeviceRng {
    DeviceRng
}

impl TryRng for DeviceRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        let mut b = [0u8; 4];
        fill(&mut b);
        Ok(u32::from_le_bytes(b))
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut b = [0u8; 8];
        fill(&mut b);
        Ok(u64::from_le_bytes(b))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        fill(dst);
        Ok(())
    }
}

impl TryCryptoRng for DeviceRng {}
