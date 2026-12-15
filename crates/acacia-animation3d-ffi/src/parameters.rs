use acacia_animation3d::components::Animator3D;
use acacia_animation3d::graph::descriptor::ParameterKind;
use acacia_loader::AssetServer;
use acacia_scripting_core::abi::{ArgError, In, Out, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

// ===========================================================================
// Parameter setters
// ===========================================================================

/// Set a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_float(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DFloat {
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
    })
}

/// Set a bool animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_bool(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DBool {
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
    })
}

/// Set an int animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_int(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DInt {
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
    })
}

/// Fire a trigger animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_trigger(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };

        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DTrigger {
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
    })
}

/// Set a Vec3 animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_vec3(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value: In<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let value = match required(value) {
            Ok(value) => value,
            Err(err) => return report("value", err),
        };
        let vec3 = glam::Vec3::new(value.x, value.y, value.z);

        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DVec3 {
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
    })
}

// ===========================================================================
// Parameter getters
// ===========================================================================

/// Read a float animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_float(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            if let Some(idx) = animator.parameter_layout.float_index(name) {
                out.write(animator.parameters.float(idx));
                StatusCode::Ok
            } else {
                set_last_error("unknown float parameter");
                StatusCode::InvalidArgument
            }
        })
    })
}

/// Read how the animator's graph declares a parameter, writing the kind as
/// `Float` 0, `Bool` 1, `Int` 2, `Trigger` 3 or `Vec3` 4. Writes under deferred
/// commands queue without validation, so this is what can check one up front.
/// Reports `NotReady` while the graph can still arrive and `InvalidArgument`
/// once it has none of that name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_parameter_kind(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        read_world(|world| {
            let entity = acacia_core::Entity::from(entity);
            if !world.is_alive(entity) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(animator) = world.get_component::<Animator3D>(entity) else {
                set_last_error("entity has no Animator3D");
                return StatusCode::ComponentNotFound;
            };
            if let Some(kind) = animator.parameter_layout.kind_of(name) {
                out.write(match kind {
                    ParameterKind::Float => 0,
                    ParameterKind::Bool => 1,
                    ParameterKind::Int => 2,
                    ParameterKind::Trigger => 3,
                    ParameterKind::Vec3 => 4,
                });
                return StatusCode::Ok;
            }
            let server = world.get_resource::<AssetServer>();
            if server.is_some_and(|server| animator.is_graph_pending(&server)) {
                return StatusCode::NotReady;
            }
            set_last_error("unknown parameter");
            StatusCode::InvalidArgument
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Read a bool animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0. Writes
/// 0 or 1 to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_bool(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            if let Some(idx) = animator.parameter_layout.bool_index(name) {
                out.write(animator.parameters.bool_val(idx) as u8);
                StatusCode::Ok
            } else {
                set_last_error("unknown bool parameter");
                StatusCode::InvalidArgument
            }
        })
    })
}

/// Read an int animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_int(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            if let Some(idx) = animator.parameter_layout.int_index(name) {
                out.write(animator.parameters.int(idx));
                StatusCode::Ok
            } else {
                set_last_error("unknown int parameter");
                StatusCode::InvalidArgument
            }
        })
    })
}

/// Read a Vec3 animation parameter by name.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_vec3(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            if let Some(idx) = animator.parameter_layout.vec3_index(name) {
                out.write(FfiVec3::from(animator.parameters.vec3(idx)));
                StatusCode::Ok
            } else {
                set_last_error("unknown vec3 parameter");
                StatusCode::InvalidArgument
            }
        })
    })
}

#[cfg(test)]
#[path = "tests/parameters/mod.rs"]
mod tests;
