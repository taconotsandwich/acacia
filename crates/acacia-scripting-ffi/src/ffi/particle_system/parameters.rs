use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiParticleParameterValue, StatusCode};
use acacia_vfx::ParameterValue;
use glam::{Vec2, Vec3, Vec4};

use super::access::{name_arg, null_pointer, with_particle_system};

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

fn encode(value: ParameterValue) -> FfiParticleParameterValue {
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
        _ => {}
    }
    out
}

/// Override the parameter `name` (UTF-8, `len` bytes) on this instance. An
/// override whose type the effect does not declare is ignored with a
/// warning at runtime.
///
/// # Safety
///
/// `name` must point to `len` readable bytes and `value` to a readable
/// `FfiParticleParameterValue`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system_set_parameter(
    entity: FfiEntity,
    system_kind: u8,
    name: *const u8,
    len: i32,
    value: *const FfiParticleParameterValue,
) -> StatusCode {
    if value.is_null() {
        return null_pointer();
    }
    let name = match unsafe { name_arg(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    let value = match decode(unsafe { &*value }) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_particle_system!(write_component_or_report, entity, system_kind, |system| {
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
/// `name` must point to `len` readable bytes and `out` to a writable
/// `FfiParticleParameterValue`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system_get_parameter(
    entity: FfiEntity,
    system_kind: u8,
    name: *const u8,
    len: i32,
    out: *mut FfiParticleParameterValue,
) -> StatusCode {
    if out.is_null() {
        return null_pointer();
    }
    let name = match unsafe { name_arg(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_particle_system!(read_component_or_report, entity, system_kind, |system| {
        match system.parameter(name) {
            Some(value) => {
                unsafe { *out = encode(value) };
                StatusCode::Ok
            }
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
/// `name` must point to `len` readable bytes and `out_has` to a writable
/// `FfiBool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system_has_parameter(
    entity: FfiEntity,
    system_kind: u8,
    name: *const u8,
    len: i32,
    out_has: *mut FfiBool,
) -> StatusCode {
    if out_has.is_null() {
        return null_pointer();
    }
    let name = match unsafe { name_arg(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_particle_system!(read_component_or_report, entity, system_kind, |system| {
        unsafe { *out_has = FfiBool::from(system.has_parameter(name)) };
        StatusCode::Ok
    })
}

/// Drop this instance's override of `name`, so the effect's default applies
/// again; `out_removed` reports whether there was one.
///
/// # Safety
///
/// `name` must point to `len` readable bytes and `out_removed` to a
/// writable `FfiBool`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system_reset_parameter(
    entity: FfiEntity,
    system_kind: u8,
    name: *const u8,
    len: i32,
    out_removed: *mut FfiBool,
) -> StatusCode {
    if out_removed.is_null() {
        return null_pointer();
    }
    let name = match unsafe { name_arg(name, len) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    with_particle_system!(write_component_or_report, entity, system_kind, |system| {
        unsafe { *out_removed = FfiBool::from(system.reset_parameter(name)) };
        StatusCode::Ok
    })
}
