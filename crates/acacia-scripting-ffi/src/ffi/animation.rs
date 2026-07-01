use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiRootMotionDelta, FfiRootMotionMode, FfiVec3};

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
            match world.get_component::<acacia_animation::components::Animator3D>(e) {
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
            match world.get_component_mut::<acacia_animation::components::Animator3D>(e) {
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

// ===========================================================================
// Parameter setters
// ===========================================================================

/// Set a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_float(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DFloat {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_float(&layout, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("unknown float parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Set a bool animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_bool(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: u8,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DBool {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value: value != 0,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_bool(&layout, name, value != 0) {
            StatusCode::Ok
        } else {
            set_last_error("unknown bool parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Set an int animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_int(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DInt {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value,
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_int(&layout, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("unknown int parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Fire a trigger animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_trigger(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DTrigger {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.set_trigger(&layout, name) {
            StatusCode::Ok
        } else {
            set_last_error("unknown trigger parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Set a Vec3 animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `value` must be a
/// valid pointer to a `FfiVec3`.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_set_vec3(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: *const FfiVec3,
) -> StatusCode {
    let name = match unsafe { str_from_raw(name_ptr, name_len) } {
        Ok(s) => s,
        Err(code) => return code,
    };
    if value.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let v = unsafe { *value };
    let vec3 = glam::Vec3::new(v.x, v.y, v.z);

    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::AnimationCommand::SetAnimator3DVec3 {
                entity: acacia_core::Entity::from(entity),
                name: name.to_string(),
                value: [vec3.x, vec3.y, vec3.z],
            },
        );
        return StatusCode::Ok;
    }

    with_animator_mut!(entity, |animator| {
        let layout = animator.parameter_layout.clone();
        if animator.parameters.set_vec3(&layout, name, vec3) {
            StatusCode::Ok
        } else {
            set_last_error("unknown vec3 parameter");
            StatusCode::InvalidArgument
        }
    })
}

// ===========================================================================
// Parameter getters
// ===========================================================================

/// Read a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_float(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut f32,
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
        if let Some(idx) = animator.parameter_layout.float_index(name) {
            unsafe { *out = animator.parameters.float(idx) };
            StatusCode::Ok
        } else {
            set_last_error("unknown float parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Read a bool animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer. Writes 0 or 1.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_bool(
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
        if let Some(idx) = animator.parameter_layout.bool_index(name) {
            unsafe { *out = animator.parameters.bool_val(idx) as u8 };
            StatusCode::Ok
        } else {
            set_last_error("unknown bool parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Read an int animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_int(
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

    with_animator!(entity, |animator| {
        if let Some(idx) = animator.parameter_layout.int_index(name) {
            unsafe { *out = animator.parameters.int(idx) };
            StatusCode::Ok
        } else {
            set_last_error("unknown int parameter");
            StatusCode::InvalidArgument
        }
    })
}

/// Read a Vec3 animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes. `out` must be a
/// valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_animator3d_get_vec3(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: *mut FfiVec3,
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
        if let Some(idx) = animator.parameter_layout.vec3_index(name) {
            let v = animator.parameters.vec3(idx);
            unsafe {
                *out = FfiVec3 {
                    x: v.x,
                    y: v.y,
                    z: v.z,
                }
            };
            StatusCode::Ok
        } else {
            set_last_error("unknown vec3 parameter");
            StatusCode::InvalidArgument
        }
    })
}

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
        match world.get_component::<acacia_animation::root_motion::RootMotionDelta>(e) {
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
        match world.get_component::<acacia_animation::components::SkeletonRef>(e) {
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
        match world.get_component::<acacia_animation::components::SkeletonRef>(e) {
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
