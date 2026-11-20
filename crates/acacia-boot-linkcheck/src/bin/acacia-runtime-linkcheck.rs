#![no_std]
#![no_main]

// The scripts under test reach the image through the linkme record slices, so
// this crate has to be in the link even though no path here names it.
extern crate acacia_boot_linkcheck;

use acacia_boot::ArenaAllocator;
#[cfg(target_os = "none")]
use acacia_boot::ffi::{
    acacia_host_exit_code, acacia_host_init, acacia_host_shutdown, acacia_host_tick,
};

#[global_allocator]
static HEAP: ArenaAllocator<262_144> = ArenaAllocator::new();

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
extern "C" fn acacia_host_on_panic(_msg_ptr: *const u8, _msg_len: usize) {}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
extern "C" fn acacia_host_log(_level: u8, _msg_ptr: *const u8, _msg_len: usize) {}

#[unsafe(no_mangle)]
#[cfg(target_os = "none")]
extern "C" fn _start() -> ! {
    // SAFETY: a null content pointer is rejected before any read.
    let _ = unsafe { acacia_host_init(core::ptr::null(), 0, core::ptr::null()) };
    let _ = acacia_host_tick(0);
    let _ = acacia_host_exit_code();
    let _ = acacia_host_shutdown();
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
#[cfg(not(target_os = "none"))]
extern "C" fn main() -> core::ffi::c_int {
    0
}
