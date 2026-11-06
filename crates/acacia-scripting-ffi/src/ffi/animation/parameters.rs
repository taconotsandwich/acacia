use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

use super::str_from_raw;

// ===========================================================================
// Parameter setters
// ===========================================================================

/// Set a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` valid UTF-8 bytes.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
