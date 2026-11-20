#![no_std]
#![no_main]

// The scripts under test reach the image through the linkme record slices, so
// this crate has to be in the link even though no path here names it.
extern crate acacia_boot_linkcheck;

#[cfg(target_os = "none")]
use core::arch::{asm, global_asm};

use acacia_boot::ArenaAllocator;
#[cfg(target_os = "none")]
use acacia_boot::ffi::{
    ACACIA_HOST_OK, acacia_host_exit_code, acacia_host_init, acacia_host_shutdown, acacia_host_tick,
};

#[cfg(target_os = "none")]
const CONTENT_ADDRESS: usize = 0x4800_0000;
#[cfg(target_os = "none")]
const CONTENT_LENGTH_ADDRESS: usize = 0x47ff_fff8;
const PL011_UART_DATA: usize = 0x0900_0000;
#[cfg(target_os = "none")]
const TICK_DELTA_NS: u64 = 16_000_000;
#[cfg(target_os = "none")]
const TICK_LIMIT: usize = 600;

// Semihost exit statuses: 64 init, 65 tick, 66 shutdown, 67 timeout; success uses the engine code.
#[cfg(target_os = "none")]
const EXIT_INIT_FAILURE: u32 = 64;
#[cfg(target_os = "none")]
const EXIT_TICK_FAILURE: u32 = 65;
#[cfg(target_os = "none")]
const EXIT_SHUTDOWN_FAILURE: u32 = 66;
#[cfg(target_os = "none")]
const EXIT_TICK_LIMIT: u32 = 67;

#[cfg(target_os = "none")]
const BOOTED_LINE: &[u8] = b"acacia-qemu: booted\n";
#[cfg(target_os = "none")]
const INIT_FAILURE_LINE: &[u8] = b"acacia-qemu: init failed\n";
#[cfg(target_os = "none")]
const TICK_FAILURE_LINE: &[u8] = b"acacia-qemu: tick failed\n";
#[cfg(target_os = "none")]
const SHUTDOWN_FAILURE_LINE: &[u8] = b"acacia-qemu: shutdown failed\n";
#[cfg(target_os = "none")]
const TICK_LIMIT_LINE: &[u8] = b"acacia-qemu: tick limit reached\n";

#[global_allocator]
#[cfg_attr(target_os = "none", unsafe(link_section = ".bss.heap"))]
static HEAP: ArenaAllocator<{ 8 * 1024 * 1024 }> = ArenaAllocator::new();

// QEMU's ELF loader zero-fills PT_LOAD memory past p_filesz, including .bss, before entry.
#[cfg(target_os = "none")]
global_asm!(
    r#"
    .section .text.boot, "ax"
    .global _start
    .type _start, %function
_start:
    mrs x0, cpacr_el1
    orr x0, x0, #(3 << 20)
    msr cpacr_el1, x0
    isb
    adrp x0, __stack_top
    add x0, x0, :lo12:__stack_top
    mov sp, x0
    bl qemu_main
1:
    wfe
    b 1b
    .size _start, . - _start
"#
);

#[unsafe(no_mangle)]
#[cfg(target_os = "none")]
extern "C" fn qemu_main() -> ! {
    // SAFETY: the harness writes one aligned u64 at this fixed guest address before reset.
    let content_len = unsafe { core::ptr::read_volatile(CONTENT_LENGTH_ADDRESS as *const u64) };
    // SAFETY: the harness loads content_len bytes of image at CONTENT_ADDRESS
    // before reset and nothing writes them while the host boots; a null seed
    // needs no bytes.
    let init = unsafe {
        acacia_host_init(
            CONTENT_ADDRESS as *const u8,
            content_len as usize,
            core::ptr::null(),
        )
    };
    if init != ACACIA_HOST_OK {
        uart_write(INIT_FAILURE_LINE);
        semihost_exit(EXIT_INIT_FAILURE);
    }
    uart_write(BOOTED_LINE);

    for _ in 0..TICK_LIMIT {
        match acacia_host_tick(TICK_DELTA_NS) {
            ACACIA_HOST_OK => {}
            1 => {
                let exit_code = acacia_host_exit_code() as u32;
                shutdown_and_exit(exit_code);
            }
            _ => {
                uart_write(TICK_FAILURE_LINE);
                shutdown_and_exit(EXIT_TICK_FAILURE);
            }
        }
    }

    uart_write(TICK_LIMIT_LINE);
    shutdown_and_exit(EXIT_TICK_LIMIT);
}

#[cfg(target_os = "none")]
fn shutdown_and_exit(status: u32) -> ! {
    if acacia_host_shutdown() != ACACIA_HOST_OK {
        uart_write(SHUTDOWN_FAILURE_LINE);
        semihost_exit(EXIT_SHUTDOWN_FAILURE);
    }
    semihost_exit(status)
}

#[repr(C)]
#[cfg(target_os = "none")]
struct SemihostExitBlock {
    reason: u64,
    status: u64,
}

#[cfg(target_os = "none")]
fn semihost_exit(status: u32) -> ! {
    const SYS_EXIT: u32 = 0x18;
    const ADP_STOPPED_APPLICATION_EXIT: u64 = 0x20026;
    let block = SemihostExitBlock {
        reason: ADP_STOPPED_APPLICATION_EXIT,
        status: u64::from(status),
    };
    // SAFETY: QEMU semihosting consumes the live, correctly aligned block before terminating.
    unsafe {
        asm!(
            "hlt #0xf000",
            in("w0") SYS_EXIT,
            in("x1") &block,
            options(noreturn)
        )
    }
}

fn uart_write(bytes: &[u8]) {
    for byte in bytes {
        // SAFETY: QEMU virt maps the PL011 data register at this fixed guest address.
        unsafe { core::ptr::write_volatile(PL011_UART_DATA as *mut u8, *byte) };
    }
}

/// Writes the `len` bytes at `bytes` to the UART and nothing past them.
///
/// A null `bytes` or a zero `len` writes nothing.
///
/// # Safety
///
/// A non-null `bytes` must name `len` readable bytes that stay unmodified for
/// the call.
unsafe fn uart_write_raw(bytes: *const u8, len: usize) {
    if len == 0 || bytes.is_null() {
        return;
    }
    // SAFETY: the caller promises len readable bytes at the non-null bytes.
    let bytes = unsafe { core::slice::from_raw_parts(bytes, len) };
    uart_write(bytes);
}

/// The firmware panic hook named by `acacia_host.h`.
///
/// # Safety
///
/// A non-null `msg_ptr` must name `msg_len` readable bytes for the call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
unsafe extern "C" fn acacia_host_on_panic(msg_ptr: *const u8, msg_len: usize) {
    // SAFETY: acacia-boot passes its own message slice, which this hook's
    // contract forwards unchanged.
    unsafe { uart_write_raw(msg_ptr, msg_len) };
    uart_write(b"\n");
}

/// The firmware log hook named by `acacia_host.h`.
///
/// # Safety
///
/// A non-null `msg_ptr` must name `msg_len` readable bytes for the call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
unsafe extern "C" fn acacia_host_log(_level: u8, msg_ptr: *const u8, msg_len: usize) {
    // SAFETY: acacia-boot passes its own message slice, which this hook's
    // contract forwards unchanged.
    unsafe { uart_write_raw(msg_ptr, msg_len) };
    uart_write(b"\n");
}

#[unsafe(no_mangle)]
#[cfg(not(target_os = "none"))]
extern "C" fn main() -> core::ffi::c_int {
    0
}
