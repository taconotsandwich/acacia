use super::registry;

/// Allocate a fresh empty [`NavMeshBuilder3D`] and return its non-zero handle.
/// Returns 0 only if the registry exhausts the u64 id space (effectively
/// never).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_builder_create() -> u64 {
    registry::insert_new_builder()
}

/// Release the builder identified by `handle`. Returns `true` when an entry
/// was removed; `false` for handle 0 / unknown ids.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_builder_destroy(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    registry::remove_builder(handle)
}

/// Clear the builder's staged input (surfaces, obstacles, modifiers, links)
/// without destroying the handle. Returns `false` for invalid handles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_builder_clear(handle: u64) -> bool {
    if handle == 0 {
        return false;
    }
    // Reset by overwriting with a fresh builder; preserves the entry's
    // handle so caller code holding the id keeps working.
    registry::replace_with_new_builder(handle)
}
