use acacia_animation3d::components::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::graph::descriptor::AnimationParameterKind;
use acacia_ffi_abi::{ArgError, In, Out, required, utf8};
use acacia_loader::AssetServer;
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

use crate::{ANIMATOR3D_OVERLAY, MISSING_ANIMATOR3D};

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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        write_component::<Animator3D, (String, f32), &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator| engine::check_set_float(animator, name, value),
            engine::apply_set_float,
        )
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let value = value != 0;
        write_component::<Animator3D, (String, bool), &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator| engine::check_set_bool(animator, name, value),
            engine::apply_set_bool,
        )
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        write_component::<Animator3D, (String, i32), &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator| engine::check_set_int(animator, name, value),
            engine::apply_set_int,
        )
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        write_component::<Animator3D, String, &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator| engine::check_set_trigger(animator, name),
            engine::apply_set_trigger,
        )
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
    acacia_ffi_abi::guard(|| {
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
        write_component::<Animator3D, (String, glam::Vec3), &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator| engine::check_set_vec3(animator, name, vec3),
            engine::apply_set_vec3,
        )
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match read_component::<Animator3D>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
        ) {
            Ok(animator) => {
                if let Some(idx) =
                    engine::parameter_layout_float_index(engine::animator_parameter_layout(&animator), name)
                {
                    out.write(engine::animator_parameters(&animator).float(idx));
                    StatusCode::Ok
                } else {
                    set_last_error("unknown float parameter");
                    StatusCode::InvalidArgument
                }
            }
            Err(status) => status,
        }
    })
}

/// Read how the animator's graph declares a parameter, writing the kind as
/// `Float` 0, `Bool` 1, `Int` 2, `Trigger` 3 or `Vec3` 4.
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
    acacia_ffi_abi::guard(|| {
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
            if let Some(kind) = engine::parameter_layout_kind_of(engine::animator_parameter_layout(&animator), name) {
                out.write(match kind {
                    AnimationParameterKind::Float => 0,
                    AnimationParameterKind::Bool => 1,
                    AnimationParameterKind::Int => 2,
                    AnimationParameterKind::Trigger => 3,
                    AnimationParameterKind::Vec3 => 4,
                });
                return StatusCode::Ok;
            }
            let server = world.get_resource::<AssetServer>();
            if server.is_some_and(|server| engine::animator_is_graph_pending(&animator, &server)) {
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match read_component::<Animator3D>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
        ) {
            Ok(animator) => {
                if let Some(idx) =
                    engine::parameter_layout_bool_index(engine::animator_parameter_layout(&animator), name)
                {
                    out.write(engine::animator_parameters(&animator).bool_val(idx) as u8);
                    StatusCode::Ok
                } else {
                    set_last_error("unknown bool parameter");
                    StatusCode::InvalidArgument
                }
            }
            Err(status) => status,
        }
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match read_component::<Animator3D>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
        ) {
            Ok(animator) => {
                if let Some(idx) =
                    engine::parameter_layout_int_index(engine::animator_parameter_layout(&animator), name)
                {
                    out.write(engine::animator_parameters(&animator).int(idx));
                    StatusCode::Ok
                } else {
                    set_last_error("unknown int parameter");
                    StatusCode::InvalidArgument
                }
            }
            Err(status) => status,
        }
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match read_component::<Animator3D>(
            acacia_core::Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
        ) {
            Ok(animator) => {
                if let Some(idx) =
                    engine::parameter_layout_vec3_index(engine::animator_parameter_layout(&animator), name)
                {
                    out.write(FfiVec3::from(engine::animator_parameters(&animator).vec3(idx)));
                    StatusCode::Ok
                } else {
                    set_last_error("unknown vec3 parameter");
                    StatusCode::InvalidArgument
                }
            }
            Err(status) => status,
        }
    })
}

#[cfg(test)]
#[path = "tests/parameters/mod.rs"]
mod tests;
