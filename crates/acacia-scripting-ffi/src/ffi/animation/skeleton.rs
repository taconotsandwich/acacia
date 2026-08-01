use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::str_from_raw;

// ===========================================================================
// Skeleton queries
// ===========================================================================

/// Get the number of bones in the entity's skeleton.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_skeleton_bone_count(
    entity: FfiEntity,
    out: *mut u32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_animation3d::components::SkeletonRef>(e) {
            Some(skel_ref) => {
                if let Some(skel_arc) = skel_ref.skeleton.get() {
                    unsafe { *out = skel_arc.bone_count as u32 };
                    StatusCode::Ok
                } else {
                    set_last_error("skeleton asset not loaded");
                    StatusCode::InvalidArgument
                }
            }
            None => {
                set_last_error("entity has no SkeletonRef");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the index of a bone by name. Writes -1 if not found.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_skeleton_get_bone_index(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<acacia_animation3d::components::SkeletonRef>(e) {
            Some(skel_ref) => {
                if let Some(skel_arc) = skel_ref.skeleton.get() {
                    let idx = skel_arc.bone_index(name).map(|i| i as i32).unwrap_or(-1);
                    unsafe { *out = idx };
                    StatusCode::Ok
                } else {
                    set_last_error("skeleton asset not loaded");
                    StatusCode::InvalidArgument
                }
            }
            None => {
                set_last_error("entity has no SkeletonRef");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
