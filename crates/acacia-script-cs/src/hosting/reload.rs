use std::path::Path;

use super::bridge::managed_types;
use super::runtime::{CoreClrRuntime, ScriptingError};

/// Function pointer types for reload operations.
/// These are resolved from the managed ReloadBridge class.
pub type SerializeAllFn =
    unsafe extern "C" fn(buffer_ptr: *mut *mut u8, buffer_len: *mut i32) -> i32;
pub type DeserializeAllFn = unsafe extern "C" fn(buffer_ptr: *const u8, buffer_len: i32) -> i32;
pub type ApplyPatchFn = unsafe extern "C" fn(
    assembly_name_ptr: *const u8,
    assembly_name_len: i32,
    metadata_delta_ptr: *const u8,
    metadata_delta_len: i32,
    il_delta_ptr: *const u8,
    il_delta_len: i32,
) -> i32;
pub type GetReloadModeFn = unsafe extern "C" fn() -> i32;
pub type PrepareForReloadFn = unsafe extern "C" fn() -> i32;
pub type CompleteReloadFn = unsafe extern "C" fn() -> i32;

/// Reload mode detected by the managed side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadMode {
    /// Method-body-only changes: apply via MetadataUpdater.
    Patch = 0,
    /// Structural changes: full serialize-unload-load-restore cycle.
    Full = 1,
}

/// Holds the managed-side reload callback function pointers.
pub struct ReloadCallbacks {
    pub serialize_all: SerializeAllFn,
    pub deserialize_all: DeserializeAllFn,
    pub apply_patch: ApplyPatchFn,
    pub get_reload_mode: GetReloadModeFn,
    pub prepare_for_reload: PrepareForReloadFn,
    pub complete_reload: CompleteReloadFn,
}

impl ReloadCallbacks {
    /// Resolve all reload callbacks from the managed assembly.
    pub fn resolve(runtime: &CoreClrRuntime, engine_dll: &Path) -> Result<Self, ScriptingError> {
        let bridge_type = managed_types::RELOAD_BRIDGE;

        // SAFETY: each `ReloadBridge` method is the `UnmanagedCallersOnly`
        // entry whose native signature is the type of the field it fills.
        unsafe {
            Ok(Self {
                serialize_all: runtime.get_function_pointer(
                    engine_dll,
                    bridge_type,
                    "SerializeAll",
                )?,
                deserialize_all: runtime.get_function_pointer(
                    engine_dll,
                    bridge_type,
                    "DeserializeAll",
                )?,
                apply_patch: runtime.get_function_pointer(engine_dll, bridge_type, "ApplyPatch")?,
                get_reload_mode: runtime.get_function_pointer(
                    engine_dll,
                    bridge_type,
                    "GetReloadMode",
                )?,
                prepare_for_reload: runtime.get_function_pointer(
                    engine_dll,
                    bridge_type,
                    "PrepareForReload",
                )?,
                complete_reload: runtime.get_function_pointer(
                    engine_dll,
                    bridge_type,
                    "CompleteReload",
                )?,
            })
        }
    }
}

/// Re-resolve all reload callback function pointers after an ALC reload.
///
/// After `full_reload` completes, the old function pointers point into the
/// unloaded assembly and are stale. This function obtains fresh pointers
/// from the newly loaded assembly via `hostfxr get_function_pointer`.
///
/// The caller must invoke this after every successful full reload and
/// replace the stale `ReloadCallbacks` with the returned value.
pub fn re_resolve_callbacks(
    runtime: &CoreClrRuntime,
    engine_dll: &Path,
) -> Result<ReloadCallbacks, ScriptingError> {
    ReloadCallbacks::resolve(runtime, engine_dll)
}

/// Perform a full reload cycle.
/// Returns Ok(()) on success or an error description.
pub fn full_reload(callbacks: &ReloadCallbacks) -> Result<(), String> {
    // Step 1: Prepare (tells managed side to snapshot state)
    // SAFETY: `PrepareForReload` takes no arguments.
    let rc = unsafe { (callbacks.prepare_for_reload)() };
    if rc != 0 {
        return Err(format!("prepare_for_reload failed with code {}", rc));
    }

    // Step 2: Serialize all dirty instances
    let mut buffer_ptr: *mut u8 = std::ptr::null_mut();
    let mut buffer_len: i32 = 0;
    // SAFETY: both out-parameters point to live locals.
    let rc = unsafe { (callbacks.serialize_all)(&mut buffer_ptr, &mut buffer_len) };
    if rc != 0 {
        return Err(format!("serialize_all failed with code {}", rc));
    }

    // Step 3: Complete reload (managed side unloads old ALC, loads new assembly)
    // SAFETY: `CompleteReload` takes no arguments.
    let rc = unsafe { (callbacks.complete_reload)() };
    if rc != 0 {
        return Err(format!("complete_reload failed with code {}", rc));
    }

    // Step 3b: After ALC reload, function pointers to managed callbacks
    // (ScriptBridge entry points) become stale. They must be re-resolved
    // via hostfxr get_function_pointer. This is handled by the caller
    // who has access to the CoreClrRuntime instance.

    // Step 4: Deserialize (restore field values into new instances).
    // A null or zero-length buffer means the managed side found no serializable
    // fields. This is not an error but may indicate fields with non-serializable
    // types were silently dropped.
    if !buffer_ptr.is_null() && buffer_len > 0 {
        // SAFETY: the buffer is the snapshot `SerializeAll` returned. The engine
        // assembly keeps it pinned until `DeserializeAll` releases it.
        let rc = unsafe { (callbacks.deserialize_all)(buffer_ptr, buffer_len) };
        if rc != 0 {
            return Err(format!("deserialize_all failed with code {}", rc));
        }
    } else {
        tracing::warn!(
            "hot-reload: serialize_all returned no data; \
             fields with non-serializable types will be lost after reload"
        );
    }

    Ok(())
}

/// Apply a patch update (method-body-only change) without serialization.
pub fn patch_reload(
    callbacks: &ReloadCallbacks,
    assembly_name: &str,
    metadata_delta: &[u8],
    il_delta: &[u8],
) -> Result<(), String> {
    // SAFETY: each pointer and length pair describes a live borrowed slice.
    let rc = unsafe {
        (callbacks.apply_patch)(
            assembly_name.as_ptr(),
            assembly_name.len() as i32,
            metadata_delta.as_ptr(),
            metadata_delta.len() as i32,
            il_delta.as_ptr(),
            il_delta.len() as i32,
        )
    };
    if rc != 0 {
        return Err(format!("apply_patch failed with code {}", rc));
    }
    Ok(())
}
