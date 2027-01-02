//! C ABI exports for runtime composite [`acacia_animation2d::skeleton::RuntimeSkin2D`]
//! instances backed by process-unique [`SyncHandleTable`] ids pointing to a
//! weak world store reference plus generational slot handle.

use acacia_animation2d::skeleton::{RuntimeSkin2DError, RuntimeSkinOwnerRef2D, RuntimeSkinTable2D, Skin2D};
use acacia_core::AssetId;
use acacia_ffi_abi::{ArgError, IdIn, Out, SyncHandleTable};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{no_world_status, read_world};
use acacia_scripting_core::{StatusCode, report};

use crate::ffi_helpers::{invalid_argument, parse_asset_id, read_utf8_arg};
use crate::refusal::refuse_runtime_skin;

static OWNERS: SyncHandleTable<RuntimeSkinOwnerRef2D> = SyncHandleTable::new();

pub(crate) fn map_runtime_skin_err(err: RuntimeSkin2DError) -> StatusCode {
    let status = match err {
        RuntimeSkin2DError::NoSkinStore | RuntimeSkin2DError::UnresolvedAsset | RuntimeSkin2DError::WorldDropped => {
            StatusCode::NotReady
        }
        RuntimeSkin2DError::EmptyAsset
        | RuntimeSkin2DError::SkeletonMismatch
        | RuntimeSkin2DError::SkinNotFound
        | RuntimeSkin2DError::SlotEntryNotFound
        | RuntimeSkin2DError::CapacityExceeded => StatusCode::InvalidArgument,
        _ => StatusCode::InternalError,
    };
    refuse_runtime_skin(status, &err)
}

pub(crate) fn resolve_owner(id: u64) -> Result<RuntimeSkinOwnerRef2D, StatusCode> {
    let Some(owner) = OWNERS.get_cloned(id) else {
        return Err(map_runtime_skin_err(RuntimeSkin2DError::SkinNotFound));
    };
    if !owner.is_world_alive() {
        return Err(map_runtime_skin_err(RuntimeSkin2DError::WorldDropped));
    }
    Ok(owner)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_skin2d_create(skeleton_id_ptr: IdIn<'_>, mut out_handle: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        out_handle.reborrow().write(0);
        let skeleton_id = match parse_asset_id("skeleton_id_ptr", skeleton_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if skeleton_id == AssetId::NIL {
            return invalid_argument("skeleton AssetId must not be nil");
        }
        read_world(|world| {
            let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::NoSkinStore);
            };
            let Some(owner) = table.create_owner(skeleton_id) else {
                return map_runtime_skin_err(RuntimeSkin2DError::CapacityExceeded);
            };
            let Some(id) = OWNERS.insert(owner.clone()) else {
                owner.release_explicit();
                set_last_error("runtime skin 2d handle table is full");
                return StatusCode::PoolFull;
            };
            out_handle.write(id);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_skin2d_add_skin(handle: u64, skin_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let skin_id = match parse_asset_id("skin_id_ptr", skin_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if skin_id == AssetId::NIL {
            return invalid_argument("skin AssetId must not be nil");
        }
        let owner = match resolve_owner(handle) {
            Ok(owner) => owner,
            Err(status) => return status,
        };
        read_world(|world| {
            let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::NoSkinStore);
            };
            if !owner.belongs_to_table(&table) {
                return invalid_argument("runtime skin belongs to another world");
            }
            let Some(server) = world.get_resource::<AssetServer>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::UnresolvedAsset);
            };
            let Some(skin_handle) = server.get_handle::<Skin2D>(skin_id) else {
                return map_runtime_skin_err(RuntimeSkin2DError::UnresolvedAsset);
            };
            let Some(skin) = skin_handle.get() else {
                return map_runtime_skin_err(RuntimeSkin2DError::UnresolvedAsset);
            };
            match owner.add_skin(&skin) {
                Ok(()) => StatusCode::Ok,
                Err(err) => map_runtime_skin_err(err),
            }
        })
        .unwrap_or_else(no_world_status)
    })
}

/// # Safety
/// `entry_name_ptr` must point to `entry_name_len` readable UTF-8 bytes when `entry_name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_skin2d_copy_slot_entry(
    handle: u64,
    slot: u16,
    entry_name_ptr: *const u8,
    entry_name_len: i32,
    source_skin_id_ptr: IdIn<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `entry_name_ptr` points to `entry_name_len` readable bytes.
        let entry_name = match unsafe { read_utf8_arg("entry_name", entry_name_ptr, entry_name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        if entry_name.is_empty() {
            return invalid_argument("entry name must not be empty");
        }
        let skin_id = match parse_asset_id("source_skin_id_ptr", source_skin_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if skin_id == AssetId::NIL {
            return invalid_argument("source skin AssetId must not be nil");
        }
        let owner = match resolve_owner(handle) {
            Ok(owner) => owner,
            Err(status) => return status,
        };
        read_world(|world| {
            let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::NoSkinStore);
            };
            if !owner.belongs_to_table(&table) {
                return invalid_argument("runtime skin belongs to another world");
            }
            let Some(server) = world.get_resource::<AssetServer>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::UnresolvedAsset);
            };
            let Some(skin_handle) = server.get_handle::<Skin2D>(skin_id) else {
                return map_runtime_skin_err(RuntimeSkin2DError::UnresolvedAsset);
            };
            let Some(skin) = skin_handle.get() else {
                return map_runtime_skin_err(RuntimeSkin2DError::UnresolvedAsset);
            };
            match owner.copy_slot_entry(slot, entry_name, &skin) {
                Ok(()) => StatusCode::Ok,
                Err(err) => map_runtime_skin_err(err),
            }
        })
        .unwrap_or_else(no_world_status)
    })
}

/// # Safety
/// `entry_name_ptr` must point to `entry_name_len` readable UTF-8 bytes when `entry_name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_skin2d_remove_slot_entry(
    handle: u64,
    slot: u16,
    entry_name_ptr: *const u8,
    entry_name_len: i32,
    out_removed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_removed.is_null() {
            return report("out_removed", ArgError::Null { len: None });
        }
        // SAFETY: Caller guarantees `entry_name_ptr` points to `entry_name_len` readable bytes.
        let entry_name = match unsafe { read_utf8_arg("entry_name", entry_name_ptr, entry_name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        if entry_name.is_empty() {
            return invalid_argument("entry name must not be empty");
        }
        let owner = match resolve_owner(handle) {
            Ok(owner) => owner,
            Err(status) => return status,
        };
        read_world(|world| {
            let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::NoSkinStore);
            };
            if !owner.belongs_to_table(&table) {
                return invalid_argument("runtime skin belongs to another world");
            }
            match owner.remove_slot_entry(slot, entry_name) {
                Ok(removed) => {
                    out_removed.write(u8::from(removed));
                    StatusCode::Ok
                }
                Err(err) => map_runtime_skin_err(err),
            }
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_skin2d_clear(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let owner = match resolve_owner(handle) {
            Ok(owner) => owner,
            Err(status) => return status,
        };
        read_world(|world| {
            let Some(table) = world.get_resource::<RuntimeSkinTable2D>() else {
                return map_runtime_skin_err(RuntimeSkin2DError::NoSkinStore);
            };
            if !owner.belongs_to_table(&table) {
                return invalid_argument("runtime skin belongs to another world");
            }
            match owner.clear() {
                Ok(()) => StatusCode::Ok,
                Err(err) => map_runtime_skin_err(err),
            }
        })
        .unwrap_or_else(no_world_status)
    })
}

/// Explicit `RuntimeSkin2D.Dispose()` release: removes the process-unique id and
/// immediately releases the underlying store slot regardless of thread or
/// whether an animator is still bound to it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_skin2d_release(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Some(owner) = OWNERS.remove(handle) {
            owner.release_explicit();
        }
        StatusCode::Ok
    })
}

/// Managed GC finalizer (`~RuntimeSkin2D()`) release: safe from any thread
/// without a bound world. Removes the process-unique id and frees the store
/// slot immediately if unbound, or defers freeing until the last bound
/// `Animator2D` or `AnimationCheckpoint` drops its pin.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_skin2d_finalize(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Some(owner) = OWNERS.remove(handle) {
            owner.release_finalized();
        }
        StatusCode::Ok
    })
}
