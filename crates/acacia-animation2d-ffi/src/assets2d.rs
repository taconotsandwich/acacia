//! C ABI exports for loaded `AnimationClip2D` and `Skeleton2D` asset queries.

use acacia_animation2d::engine;
use acacia_animation2d::skeleton::Skeleton2D;
use acacia_animation2d::tracks::AnimationClip2D;
use acacia_core::AssetId;
use acacia_ffi_abi::{ArgError, IdIn, IdOut, Out};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{no_world_status, read_world};
use acacia_scripting_core::{StatusCode, report};

use crate::ffi_helpers::{invalid_argument, parse_asset_id, read_utf8_arg};

fn with_loaded_skeleton<R>(asset_id_ptr: IdIn<'_>, f: impl FnOnce(&Skeleton2D) -> R) -> Result<R, StatusCode> {
    let id = parse_asset_id("asset_id_ptr", asset_id_ptr)?;
    if id == AssetId::NIL {
        return Err(invalid_argument("skeleton AssetId must not be nil"));
    }
    read_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer is not available");
            return Err(StatusCode::NotReady);
        };
        let Some(handle) = server.get_handle::<Skeleton2D>(id) else {
            set_last_error("Skeleton2D asset is not loaded");
            return Err(StatusCode::NotReady);
        };
        let Some(skeleton) = handle.get() else {
            set_last_error("Skeleton2D asset is not loaded");
            return Err(StatusCode::NotReady);
        };
        Ok(f(&skeleton))
    })
    .unwrap_or_else(|| Err(no_world_status()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animation_clip2d_duration(asset_id_ptr: IdIn<'_>, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let id = match parse_asset_id("asset_id_ptr", asset_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if id == AssetId::NIL {
            return invalid_argument("clip AssetId must not be nil");
        }
        read_world(|world| {
            let Some(server) = world.get_resource::<AssetServer>() else {
                set_last_error("AssetServer is not available");
                return StatusCode::NotReady;
            };
            let Some(handle) = server.get_handle::<AnimationClip2D>(id) else {
                set_last_error("AnimationClip2D asset is not loaded");
                return StatusCode::NotReady;
            };
            let Some(clip) = handle.get() else {
                set_last_error("AnimationClip2D asset is not loaded");
                return StatusCode::NotReady;
            };
            out.write(engine::clip_2d_duration(&clip));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton2d_asset_bone_count(asset_id_ptr: IdIn<'_>, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_loaded_skeleton(asset_id_ptr, |skeleton| {
            u32::from(engine::skeleton_bone_count(skeleton))
        }) {
            Ok(count) => {
                out.write(count);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_skeleton2d_asset_slot_count(asset_id_ptr: IdIn<'_>, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_loaded_skeleton(asset_id_ptr, |skeleton| {
            u32::from(engine::skeleton_slot_count(skeleton))
        }) {
            Ok(count) => {
                out.write(count);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

unsafe fn lookup_skeleton_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
    label: &str,
    lookup: fn(&Skeleton2D, &str) -> Option<u16>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
    let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    if name.is_empty() {
        return invalid_argument(&format!("{label} name must not be empty"));
    }
    match with_loaded_skeleton(asset_id_ptr, |skeleton| lookup(skeleton, name)) {
        Ok(Some(idx)) => {
            out.write(i32::from(idx));
            StatusCode::Ok
        }
        Ok(None) => {
            out.write(-1);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_bone_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_index(
                asset_id_ptr,
                name_ptr,
                name_len,
                out,
                "bone",
                engine::skeleton_bone_index,
            )
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_slot_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_index(
                asset_id_ptr,
                name_ptr,
                name_len,
                out,
                "slot",
                engine::skeleton_slot_index,
            )
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_ik_constraint_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_index(
                asset_id_ptr,
                name_ptr,
                name_len,
                out,
                "IK constraint",
                engine::skeleton_ik_constraint_index,
            )
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_transform_constraint_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_index(
                asset_id_ptr,
                name_ptr,
                name_len,
                out,
                "transform constraint",
                engine::skeleton_transform_constraint_index,
            )
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_path_constraint_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_index(
                asset_id_ptr,
                name_ptr,
                name_len,
                out,
                "path constraint",
                engine::skeleton_path_constraint_index,
            )
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_physics_constraint_index(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_index(
                asset_id_ptr,
                name_ptr,
                name_len,
                out,
                "physics constraint",
                engine::skeleton_physics_constraint_index,
            )
        }
    })
}

unsafe fn lookup_skeleton_subasset(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out_has: Out<'_, u8>,
    out_asset_id: IdOut<'_>,
    label: &str,
    lookup: fn(&Skeleton2D, &str) -> Option<AssetId>,
) -> StatusCode {
    if out_has.is_null() {
        return report("out_has", ArgError::Null { len: None });
    }
    if out_asset_id.is_null() {
        return report("out_asset_id", ArgError::Null { len: None });
    }
    // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
    let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    if name.is_empty() {
        return invalid_argument(&format!("{label} name must not be empty"));
    }
    match with_loaded_skeleton(asset_id_ptr, |skeleton| lookup(skeleton, name)) {
        Ok(Some(id)) => {
            out_has.write(1);
            out_asset_id.write(*id.value().as_bytes());
            StatusCode::Ok
        }
        Ok(None) => {
            out_has.write(0);
            out_asset_id.write([0u8; 16]);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_clip(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out_has: Out<'_, u8>,
    out_asset_id: IdOut<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_subasset(
                asset_id_ptr,
                name_ptr,
                name_len,
                out_has,
                out_asset_id,
                "clip",
                engine::skeleton_named_clip,
            )
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_skeleton2d_asset_get_skin(
    asset_id_ptr: IdIn<'_>,
    name_ptr: *const u8,
    name_len: i32,
    out_has: Out<'_, u8>,
    out_asset_id: IdOut<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
        unsafe {
            lookup_skeleton_subasset(
                asset_id_ptr,
                name_ptr,
                name_len,
                out_has,
                out_asset_id,
                "skin",
                engine::skeleton_named_skin,
            )
        }
    })
}
