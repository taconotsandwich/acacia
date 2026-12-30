use std::path::Path;

use super::bridge::managed_types;
use super::runtime::{CoreClrRuntime, ScriptingError};

/// Function pointer types for reload operations.
/// These are resolved from the managed ReloadBridge class.
pub type SerializeAllFn = unsafe extern "C" fn(buffer_ptr: *mut *mut u8, buffer_len: *mut i32) -> i32;
pub type DeserializeAllFn = unsafe extern "C" fn(buffer_ptr: *const u8, buffer_len: i32) -> i32;
pub type ApplyPatchFn = unsafe extern "C" fn(
    assembly_name_ptr: *const u8,
    assembly_name_len: i32,
    metadata_delta_ptr: *const u8,
    metadata_delta_len: i32,
    il_delta_ptr: *const u8,
    il_delta_len: i32,
) -> i32;
pub type GetReloadModeFn = extern "C" fn() -> i32;
pub type PrepareForReloadFn = extern "C" fn() -> i32;
pub type CancelReloadFn = extern "C" fn() -> i32;
pub type CompleteReloadFn = extern "C" fn() -> i32;

/// Holds the managed-side reload callback function pointers.
pub struct ReloadCallbacks {
    pub serialize_all: SerializeAllFn,
    pub deserialize_all: DeserializeAllFn,
    pub apply_patch: ApplyPatchFn,
    pub get_reload_mode: GetReloadModeFn,
    pub prepare_for_reload: PrepareForReloadFn,
    pub cancel_reload: CancelReloadFn,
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
                serialize_all: runtime.get_function_pointer(engine_dll, bridge_type, "SerializeAll")?,
                deserialize_all: runtime.get_function_pointer(engine_dll, bridge_type, "DeserializeAll")?,
                apply_patch: runtime.get_function_pointer(engine_dll, bridge_type, "ApplyPatch")?,
                get_reload_mode: runtime.get_function_pointer(engine_dll, bridge_type, "GetReloadMode")?,
                prepare_for_reload: runtime.get_function_pointer(engine_dll, bridge_type, "PrepareForReload")?,
                cancel_reload: runtime.get_function_pointer(engine_dll, bridge_type, "CancelReload")?,
                complete_reload: runtime.get_function_pointer(engine_dll, bridge_type, "CompleteReload")?,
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
pub fn re_resolve_callbacks(runtime: &CoreClrRuntime, engine_dll: &Path) -> Result<ReloadCallbacks, ScriptingError> {
    ReloadCallbacks::resolve(runtime, engine_dll)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManagedReloadError {
    #[error("prepare_for_reload failed with code {code}")]
    PrepareForReload { code: i32 },
    #[error("serialize_all failed with code {code}")]
    SerializeAll { code: i32 },
    #[error("complete_reload failed with code {code}")]
    CompleteReload { code: i32 },
    #[error("deserialize_all failed with code {code}")]
    DeserializeAll { code: i32 },
    #[error("apply_patch failed with code {code}")]
    ApplyPatch { code: i32 },
}

/// Perform a full reload cycle.
/// Returns Ok(()) on success or a typed reload failure.
pub fn full_reload(callbacks: &ReloadCallbacks) -> Result<(), ManagedReloadError> {
    // Step 1: Prepare (managed side loads the rebuilt assembly without running it)
    let rc = (callbacks.prepare_for_reload)();
    if rc != 0 {
        return Err(ManagedReloadError::PrepareForReload { code: rc });
    }

    // Step 2: Serialize all dirty instances
    let mut buffer_ptr: *mut u8 = std::ptr::null_mut();
    let mut buffer_len: i32 = 0;
    // SAFETY: both out-parameters point to live locals.
    let rc = unsafe { (callbacks.serialize_all)(&mut buffer_ptr, &mut buffer_len) };
    if rc != 0 {
        return Err(ManagedReloadError::SerializeAll { code: rc });
    }

    // Step 3: Complete reload (managed side unloads old ALC, starts the rebuilt assembly)
    let rc = (callbacks.complete_reload)();
    if rc != 0 {
        return Err(ManagedReloadError::CompleteReload { code: rc });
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
            return Err(ManagedReloadError::DeserializeAll { code: rc });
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
) -> Result<(), ManagedReloadError> {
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
        return Err(ManagedReloadError::ApplyPatch { code: rc });
    }
    Ok(())
}
