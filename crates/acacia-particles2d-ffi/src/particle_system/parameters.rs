use acacia_scripting_core::abi::{ArgError, In, Out, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiParticleParameterValue, StatusCode, report};
use acacia_vfx::ParameterValue;
use glam::{Vec2, Vec3, Vec4};

use super::access::with_particle_system;

/// `FfiParticleParameterValue::kind` codes.
const KIND_FLOAT: u8 = 0;
const KIND_INT: u8 = 1;
const KIND_BOOL: u8 = 2;
const KIND_VEC2: u8 = 3;
const KIND_VEC3: u8 = 4;
const KIND_COLOR: u8 = 5;

fn decode(value: &FfiParticleParameterValue) -> Result<ParameterValue, StatusCode> {
    if ![value.x, value.y, value.z, value.w]
        .iter()
        .all(|component| component.is_finite())
    {
        set_last_error("parameter values must be finite");
        return Err(StatusCode::InvalidArgument);
    }
    let decoded = match value.kind {
        KIND_FLOAT => ParameterValue::Float(value.x),
        KIND_INT => ParameterValue::Int(value.int_value),
        KIND_BOOL => ParameterValue::Bool(value.x != 0.0),
        KIND_VEC2 => ParameterValue::Vec2(Vec2::new(value.x, value.y)),
        KIND_VEC3 => ParameterValue::Vec3(Vec3::new(value.x, value.y, value.z)),
        KIND_COLOR => ParameterValue::Color(Vec4::new(value.x, value.y, value.z, value.w)),
        _ => {
            set_last_error("value.kind must be 0 to 5");
            return Err(StatusCode::InvalidArgument);
        }
    };
    Ok(decoded)
}

/// `None` for a value kind this ABI has no code for.
fn encode(value: ParameterValue) -> Option<FfiParticleParameterValue> {
    let mut out = FfiParticleParameterValue {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 0.0,
        int_value: 0,
        kind: KIND_FLOAT,
    };
    match value {
        ParameterValue::Float(x) => out.x = x,
        ParameterValue::Int(i) => {
            out.kind = KIND_INT;
            out.int_value = i;
            out.x = i as f32;
        }
        ParameterValue::Bool(b) => {
            out.kind = KIND_BOOL;
            out.x = if b { 1.0 } else { 0.0 };
        }
        ParameterValue::Vec2(v) => {
            out.kind = KIND_VEC2;
            [out.x, out.y] = v.to_array();
        }
        ParameterValue::Vec3(v) => {
            out.kind = KIND_VEC3;
            [out.x, out.y, out.z] = v.to_array();
        }
        ParameterValue::Color(v) => {
            out.kind = KIND_COLOR;
            [out.x, out.y, out.z, out.w] = v.to_array();
        }
        _ => return None,
    }
    Some(out)
}

/// Override the parameter `name` (UTF-8, `len` bytes) on this instance. An
/// override whose type the effect does not declare is ignored with a
/// warning at runtime.
///
/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_set_parameter(
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    value: In<'_, FfiParticleParameterValue>,
) -> StatusCode {
    let value = match required(value) {
        Ok(value) => value,
        Err(err) => return report("value", err),
    };
    // SAFETY: C# passes `name` as `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    let value = match decode(value) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.set_parameter(name, value);
        StatusCode::Ok
    })
}

/// Read the value the parameter `name` runs with: the instance override,
/// else the effect's default. `InvalidArgument` when the effect (once
/// loaded) declares no such parameter.
///
/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_get_parameter(
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    out: Out<'_, FfiParticleParameterValue>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `name` as `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    with_particle_system!(read_component_or_report, entity, backend, |system| {
        match system.parameter(name) {
            Some(value) => match encode(value) {
                Some(value) => {
                    out.write(value);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("the parameter's value kind has no FFI code");
                    StatusCode::Unsupported
                }
            },
            None => {
                set_last_error("the effect declares no such parameter (or has not loaded)");
                StatusCode::InvalidArgument
            }
        }
    })
}

/// Whether the effect declares the parameter `name`.
///
/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_has_parameter(
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    out_has: Out<'_, FfiBool>,
) -> StatusCode {
    if out_has.is_null() {
        return report("out_has", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `name` as `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    with_particle_system!(read_component_or_report, entity, backend, |system| {
        out_has.write(FfiBool::from(system.has_parameter(name)));
        StatusCode::Ok
    })
}

/// Drop this instance's override of `name`, so the effect's default applies
/// again; `out_removed` reports whether there was one.
///
/// # Safety
///
/// `name` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_reset_parameter(
    entity: FfiEntity,
    backend: u8,
    name: *const u8,
    len: i32,
    out_removed: Out<'_, FfiBool>,
) -> StatusCode {
    if out_removed.is_null() {
        return report("out_removed", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `name` as `len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name, len) } {
        Ok(name) => name,
        Err(err) => return report("name", err),
    };
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        out_removed.write(FfiBool::from(system.reset_parameter(name)));
        StatusCode::Ok
    })
}
