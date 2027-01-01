use acacia_animation_core::AnimationParameterName;
use acacia_animation_core::engine::{animation_parameter_kind_raw, parameter_layout_kind_of};
use acacia_animation_ffi::parameter_access::{ParameterAccess, ParameterValue};
use acacia_animation3d::components::Animator3D;
use acacia_animation3d::engine;
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_ffi_abi::{ArgError, In, Out, required, utf8};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

use crate::{ANIMATOR3D_OVERLAY, MISSING_ANIMATOR3D};

const PARAMETERS: ParameterAccess = ParameterAccess {
    animator_overlay: ANIMATOR3D_OVERLAY,
    parameter_overlay: "acacia.animation3d.animator3d.parameters",
    missing: MISSING_ANIMATOR3D,
};

// ===========================================================================
// Parameter setters
// ===========================================================================

/// Set the float animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_float(entity: FfiEntity, parameter: u32, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        PARAMETERS.write(
            acacia_core::Entity::from(entity),
            |animator: &Animator3D| engine::check_set_float(animator, name, value),
            engine::apply_set_float,
            |(name, value)| Some((*name, ParameterValue::Float(*value))),
        )
    })
}

/// Set the bool animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_bool(entity: FfiEntity, parameter: u32, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        let value = value != 0;
        PARAMETERS.write(
            acacia_core::Entity::from(entity),
            |animator: &Animator3D| engine::check_set_bool(animator, name, value),
            engine::apply_set_bool,
            |(name, value)| Some((*name, ParameterValue::Bool(*value))),
        )
    })
}

/// Set the int animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_int(entity: FfiEntity, parameter: u32, value: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        PARAMETERS.write(
            acacia_core::Entity::from(entity),
            |animator: &Animator3D| engine::check_set_int(animator, name, value),
            engine::apply_set_int,
            |(name, value)| Some((*name, ParameterValue::Int(*value))),
        )
    })
}

/// Fire the trigger animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_trigger(entity: FfiEntity, parameter: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        PARAMETERS.write(
            acacia_core::Entity::from(entity),
            |animator: &Animator3D| engine::check_set_trigger(animator, name),
            engine::apply_set_trigger,
            |_| None,
        )
    })
}

/// Set the Vec3 animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_vec3(entity: FfiEntity, parameter: u32, value: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        let value = match required(value) {
            Ok(value) => value,
            Err(err) => return report("value", err),
        };
        let vec3 = glam::Vec3::new(value.x, value.y, value.z);
        PARAMETERS.write(
            acacia_core::Entity::from(entity),
            |animator: &Animator3D| engine::check_set_vec3(animator, name, vec3),
            engine::apply_set_vec3,
            |(name, value)| Some((*name, ParameterValue::Vec3(FfiVec3::from(*value)))),
        )
    })
}

// ===========================================================================
// Parameter getters
// ===========================================================================

/// Read the float animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_float(entity: FfiEntity, parameter: u32, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match PARAMETERS.read(
            acacia_core::Entity::from(entity),
            name,
            ParameterValue::float,
            engine::animator_get_float,
            "unknown float parameter",
        ) {
            Ok(value) => {
                out.write(value);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read how the loaded graph `handle` holds declares the parameter `name`, as
/// the animator's own lookup names kinds. `NotReady` while the graph is not
/// loaded and `InvalidArgument` when it has none of that name.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` readable UTF-8 bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_graph3d_parameter_kind(
    handle: u64,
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
        let graph = acacia_scripting_core::assets::asset_handles()
            .get(&handle)
            .and_then(|untyped| untyped.value().handle().typed::<AnimationGraph3D>())
            .and_then(|graph| graph.get());
        let Some(graph) = graph else {
            set_last_error("animation graph is not loaded");
            return StatusCode::NotReady;
        };
        let Some(kind) = parameter_layout_kind_of(engine::graph_parameter_layout(&graph), name) else {
            set_last_error("unknown parameter");
            return StatusCode::InvalidArgument;
        };
        out.write(animation_parameter_kind_raw(kind));
        StatusCode::Ok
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
            if let Some(kind) = parameter_layout_kind_of(engine::animator_parameter_layout(&animator), name) {
                out.write(animation_parameter_kind_raw(kind));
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

/// Read the bool animation parameter whose interned name is `parameter`,
/// writing 0 or 1 to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_bool(entity: FfiEntity, parameter: u32, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match PARAMETERS.read(
            acacia_core::Entity::from(entity),
            name,
            ParameterValue::bool,
            engine::animator_get_bool,
            "unknown bool parameter",
        ) {
            Ok(value) => {
                out.write(value as u8);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read the int animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_int(entity: FfiEntity, parameter: u32, out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match PARAMETERS.read(
            acacia_core::Entity::from(entity),
            name,
            ParameterValue::int,
            engine::animator_get_int,
            "unknown int parameter",
        ) {
            Ok(value) => {
                out.write(value);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read the Vec3 animation parameter whose interned name is `parameter`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_vec3(entity: FfiEntity, parameter: u32, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let name = AnimationParameterName::from_raw(parameter);
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match PARAMETERS.read(
            acacia_core::Entity::from(entity),
            name,
            ParameterValue::vec3,
            |animator: &Animator3D, name| engine::animator_get_vec3(animator, name).map(FfiVec3::from),
            "unknown vec3 parameter",
        ) {
            Ok(value) => {
                out.write(value);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg(test)]
#[path = "tests/parameters/mod.rs"]
mod tests;
