use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiRootMotionDelta, FfiRootMotionMode};

// ---------------------------------------------------------------------------
// Helper: read a UTF-8 string from raw pointer + length
// ---------------------------------------------------------------------------

pub(super) unsafe fn str_from_raw(ptr: *const u8, len: i32) -> Result<&'static str, StatusCode> {
    if ptr.is_null() || len < 0 {
        set_last_error("null or negative-length string pointer");
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(bytes).map_err(|_| {
        set_last_error("invalid UTF-8 in parameter name");
        StatusCode::InvalidArgument
    })
}

// ---------------------------------------------------------------------------
// Helper: get Animator3D component (read-only)
// ---------------------------------------------------------------------------

macro_rules! with_animator {
    ($entity:expr, |$animator:ident| $body:expr) => {
        match with_world(|world| {
            let e = acacia_core::Entity::from($entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<acacia_animation3d::components::Animator3D>(e) {
                Some($animator) => $body,
                None => {
                    set_last_error("entity has no Animator3D");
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
    };
}

macro_rules! with_animator_mut {
    ($entity:expr, |$animator:ident| $body:expr) => {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from($entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<acacia_animation3d::components::Animator3D>(e) {
                Some($animator) => $body,
                None => {
                    set_last_error("entity has no Animator3D");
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
    };
}

mod parameters;
pub use parameters::{
    acacia_animator3d_get_bool, acacia_animator3d_get_float, acacia_animator3d_get_int,
    acacia_animator3d_get_vec3, acacia_animator3d_set_bool, acacia_animator3d_set_float,
    acacia_animator3d_set_int, acacia_animator3d_set_trigger, acacia_animator3d_set_vec3,
};

// ===========================================================================
// Animator3D properties
// ===========================================================================

/// Get the playback speed multiplier of the Animator3D.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_speed(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    with_animator!(entity, |animator| {
        unsafe { *out = animator.speed };
        StatusCode::Ok
    })
}

/// Set the playback speed multiplier of the Animator3D.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DSpeed {
                entity: acacia_core::Entity::from(entity),
                speed,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.speed = speed;
        StatusCode::Ok
    })
}

/// Get whether the Animator3D is enabled.
///
/// # Safety
///
/// `out` must be a valid writable pointer. Writes 0 or 1.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_enabled(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    with_animator!(entity, |animator| {
        unsafe { *out = animator.enabled as u8 };
        StatusCode::Ok
    })
}

/// Enable or disable the Animator3D.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_enabled(
    entity: FfiEntity,
    enabled: u8,
) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DEnabled {
                entity: acacia_core::Entity::from(entity),
                enabled: enabled != 0,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.enabled = enabled != 0;
        StatusCode::Ok
    })
}

/// Get the root motion mode as a RootMotionMode enum value.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_root_motion_mode(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    with_animator!(entity, |animator| {
        unsafe { *out = crate::conversions::root_motion_mode_to_ffi(animator.root_motion_mode).0 };
        StatusCode::Ok
    })
}

/// Set the root motion mode from a RootMotionMode enum value.
///
/// # Safety
///
/// Caller must ensure a valid world pointer is set.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_root_motion_mode(
    entity: FfiEntity,
    mode: u8,
) -> StatusCode {
    let rm_mode = crate::conversions::root_motion_mode_from_ffi(FfiRootMotionMode(mode));

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DRootMotionMode {
                entity: acacia_core::Entity::from(entity),
                mode: rm_mode,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        animator.root_motion_mode = rm_mode;
        StatusCode::Ok
    })
}

/// Read the root motion delta (translation + rotation) from the current frame.
///
/// # Safety
///
/// `out` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_root_motion_delta(
    entity: FfiEntity,
    out: *mut FfiRootMotionDelta,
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
        match world.get_component::<acacia_animation3d::root_motion::RootMotionDelta>(e) {
            Some(delta) => {
                unsafe {
                    *out = crate::conversions::root_motion_delta_to_ffi(*delta);
                };
                StatusCode::Ok
            }
            None => {
                // No RootMotionDelta component — write zero delta.
                unsafe {
                    *out = FfiRootMotionDelta {
                        translation: glam::Vec3::ZERO,
                        rotation: glam::Quat::IDENTITY,
                    };
                };
                StatusCode::Ok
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

// ===========================================================================
// Tag queries
// ===========================================================================

/// Check if a named animation tag is currently active.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer. Writes 0 or 1.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_is_tag_active(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut u8,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    with_animator!(entity, |animator| {
        unsafe { *out = animator.is_tag_active(name) as u8 };
        StatusCode::Ok
    })
}

mod montage;
pub use montage::{
    acacia_animator3d_is_montage_active, acacia_animator3d_montage_jump,
    acacia_animator3d_play_montage, acacia_animator3d_stop_montage,
};

mod skeleton;
pub use skeleton::{acacia_skeleton_bone_count, acacia_skeleton_get_bone_index};
