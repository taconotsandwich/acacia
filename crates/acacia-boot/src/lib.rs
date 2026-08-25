#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod alloc_arena;
mod error;
#[cfg(feature = "bare")]
pub mod ffi;
mod host;
mod image;
mod scripts;
#[cfg(all(feature = "desktop", any(target_os = "macos", target_os = "linux")))]
pub mod shell_libc;
#[cfg(any(test, feature = "test-fixtures"))]
pub mod test_fixtures;
mod world;

pub use acacia_app::AppExit;
pub use acacia_script_rs::ScriptManifest;
pub use alloc_arena::ArenaAllocator;
pub use error::{BootError, RunError, ShutdownError, TickError};
pub use host::{run_headless_once, run_ticks, Host, TickStatus};
pub use image::{decode_boot_content, scoped_setting_identity, BootContent};
pub use scripts::{
    install_pending_script_attach_pass, native_data_registry, native_script_registry,
    route_pending_scripts, wire_scripts, AttachFailures, NativeDataRegistryHandle,
    NativeScriptRegistryHandle,
};
pub use world::load_startup_node;

#[cfg(all(
    not(feature = "std"),
    feature = "desktop",
    any(target_os = "macos", target_os = "linux")
))]
#[global_allocator]
static GLOBAL: shell_libc::LibcAllocator = shell_libc::LibcAllocator;

#[cfg(all(
    not(feature = "std"),
    feature = "desktop",
    any(target_os = "macos", target_os = "linux")
))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    shell_libc::panic_abort(info)
}

#[cfg(all(
    not(feature = "std"),
    feature = "bare",
    not(all(feature = "desktop", any(target_os = "macos", target_os = "linux")))
))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    ffi::report_panic(info)
}

#[cfg(not(feature = "std"))]
#[no_mangle]
pub extern "C" fn rust_eh_personality() {
    // The linker decides whether this stays; panic=abort and prebuilt alloc may reference it.
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
