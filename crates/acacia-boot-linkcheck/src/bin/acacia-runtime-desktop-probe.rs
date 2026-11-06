#![no_std]
#![no_main]

// The scripts under test reach the image through the linkme record slices, so
// this crate has to be in the link even though no path here names it.
extern crate acacia_boot_linkcheck;

use core::ffi::{c_char, c_int};

#[unsafe(no_mangle)]
extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    acacia_boot::shell_libc::run(argc, argv)
}
