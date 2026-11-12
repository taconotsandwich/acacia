#![no_std]
#![no_main]

// The scripts under test reach the image through the linkme record slices, so
// this crate has to be in the link even though no path here names it.
extern crate acacia_boot_linkcheck;

use core::ffi::{c_char, c_int};

/// # Safety
///
/// Only the C runtime calls this, with argc and an argv of argc NUL-terminated
/// strings that outlive main.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    // SAFETY: the C runtime passes argc and an argv of argc NUL-terminated
    // strings that outlive main.
    unsafe { acacia_boot::shell_libc::run(argc, argv) }
}
