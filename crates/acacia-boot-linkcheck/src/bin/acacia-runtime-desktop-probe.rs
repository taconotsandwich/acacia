#![no_std]
#![no_main]

use core::ffi::{c_char, c_int};

use acacia_boot::ScriptManifest;

#[no_mangle]
extern "C" fn acacia_host_scripts_manifest() -> *const ScriptManifest {
    acacia_boot_linkcheck::_acacia_scripts()
}

#[no_mangle]
extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    acacia_boot::shell_libc::run(argc, argv)
}
