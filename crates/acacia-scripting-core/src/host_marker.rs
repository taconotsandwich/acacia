//! Sentinel symbol used by managed hosts to detect whether the current
//! process image carries the live acacia FFI surface.
//!
//! ## The problem
//!
//! `WORLD_CONTEXT` (in [`crate::ffi::world_ptr`]) is a `thread_local!`
//! that lives wherever `acacia-scripting-core` is statically linked.
//! Production hosts statically link the FFI into a single binary, so
//! there is exactly one copy and managed P/Invoke calls land on the
//! same one the runtime sets the world pointer on.
//!
//! Hosts that also have a *side cdylib* in their library search path —
//! e.g. `cargo test` runs from `target/debug/`, where
//! `libacacia_net.dylib` (which also statically links
//! `acacia-scripting-core`) is reachable via
//! `DYLD_FALLBACK_LIBRARY_PATH` — end up with **two copies** of
//! `WORLD_CONTEXT`. The runtime sets one; CoreCLR resolves the
//! P/Invoke against the other; `with_world` reads `Unborrowed` and
//! every FFI call that needs the world fails as "not alive."
//!
//! ## The contract
//!
//! Hosts that intend to *provide* the live FFI surface (the one whose
//! `WORLD_CONTEXT` the Rust runtime drives) must reference
//! [`acacia_ffi_main_program_marker`] from their
//! `retain_managed_pinvoke_exports` (or equivalent) so the linker
//! keeps it in the binary's dynamic symbol table.
//!
//! Managed code's
//! [`NativeLibraryResolver`](../../dotnet/Acacia/Engine/NativeLibraryResolver.cs)
//! probes for this symbol on the main program handle. If present, all
//! `acacia_ffi` P/Invoke calls are resolved against the main program.
//! If absent, the resolver falls back to a side cdylib such as
//! `libacacia_net`. This symbol exists *only* for that probe — it
//! takes no parameters, performs no work, and is never called from
//! Rust code paths.

/// Sentinel function. See module-level docs.
///
/// Returns a 32-bit marker the resolver can also use to spot ABI drift
/// at probe time. Bump the value if the FFI ABI changes incompatibly.
pub const ACACIA_FFI_ABI_V1: u32 = 0xACAC_1A01;

#[no_mangle]
pub extern "C" fn acacia_ffi_main_program_marker() -> u32 {
    ACACIA_FFI_ABI_V1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_program_marker_returns_the_v1_abi() {
        assert_eq!(acacia_ffi_main_program_marker(), ACACIA_FFI_ABI_V1);
    }
}
