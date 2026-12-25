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
mod host;
mod image;
mod scripts;
#[cfg(feature = "bare")]
pub mod shell_bare;
#[cfg(all(feature = "desktop", any(target_os = "macos", target_os = "linux")))]
pub mod shell_libc;
#[cfg(any(test, feature = "test-fixtures"))]
pub mod test_fixtures;
mod world;

pub use acacia_app::AppExit;
pub use acacia_engine_identity::{EngineBuildIdentity, compiled as engine_identity};
pub use alloc_arena::ArenaAllocator;
pub use error::{BootError, RunError, TickError};
pub use host::{Host, TickStatus, run_headless_once, run_ticks};
pub use image::{BootContent, ScopedSettingPathError, decode_boot_content, scoped_setting_identity};
pub use scripts::{
    AttachFailures, NativeDataRegistryHandle, NativeScriptRegistryHandle, install_pending_script_attach_pass,
    native_data_registry, native_script_registry, route_pending_scripts, wire_scripts,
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
    not(test),
    not(feature = "std"),
    feature = "desktop",
    any(target_os = "macos", target_os = "linux")
))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    shell_libc::panic_abort(info)
}

#[cfg(all(
    not(test),
    not(feature = "std"),
    feature = "bare",
    not(all(feature = "desktop", any(target_os = "macos", target_os = "linux")))
))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    shell_bare::report_panic(info)
}

// `bare` and `desktop` name the two no_std hosts this crate links itself, and
// neither has libstd to define the personality routine that the prebuilt core
// and alloc rlibs still reference. Without one of those features the crate is
// merely an rlib inside someone else's link, which may carry libstd and its own
// definition, so defining it there is a duplicate symbol rather than a shim.
#[cfg(all(not(test), not(feature = "std"), any(feature = "bare", feature = "desktop")))]
#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}

// The other half of that same unwinder ABI. A hosted gnu target links the
// prebuilt `core` and `alloc` rlibs, which are compiled `panic = "unwind"` and
// keep landing pads that call `_Unwind_Resume`; the panic handler above aborts,
// so those edges are unreachable, but the reference still has to resolve. rustc
// links this shell with `-nodefaultlibs` and there is no libstd here to name the
// unwinder the way its own `unwind` crate does, so the crate performing the link
// has to name it: `libgcc_s` is where the platform keeps the routine. The other
// two no_std links need no counterpart. A bare target defaults to
// `panic = "abort"`, so its prebuilt rlibs carry no landing pads at all, and
// Darwin keeps `_Unwind_Resume` in the libSystem every link there already gets.
#[cfg(all(not(feature = "std"), feature = "desktop", target_os = "linux", target_env = "gnu"))]
#[link(name = "gcc_s")]
unsafe extern "C" {}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
