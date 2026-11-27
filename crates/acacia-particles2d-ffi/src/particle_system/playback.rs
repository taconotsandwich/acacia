use acacia_scripting_core::abi::{In, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiParticleEmitParams, StatusCode, report};
use acacia_vfx::{EmitParams, StopBehavior};

use super::access::with_particle_system;

/// `FfiParticleEmitParams::flags` bits.
const EMIT_POSITION: u32 = 1;
const EMIT_VELOCITY: u32 = 2;
const EMIT_LIFETIME: u32 = 4;
const EMIT_SIZE: u32 = 8;
const EMIT_ROTATION: u32 = 16;
const EMIT_ANGULAR_VELOCITY: u32 = 32;
const EMIT_COLOR: u32 = 64;
const EMIT_APPLY_SHAPE: u32 = 128;
const EMIT_KNOWN: u32 = 255;

/// Start or resume playing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_play(entity: FfiEntity, backend: u8) -> StatusCode {
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.play();
        StatusCode::Ok
    })
}

/// Freeze the system, keeping its particles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_pause(entity: FfiEntity, backend: u8) -> StatusCode {
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.pause();
        StatusCode::Ok
    })
}

/// Stop emitting: `behavior` 0 lets the live particles finish, 1 clears
/// them.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_stop(
    entity: FfiEntity,
    backend: u8,
    behavior: u8,
) -> StatusCode {
    let behavior = match behavior {
        0 => StopBehavior::StopEmitting,
        1 => StopBehavior::StopEmittingAndClear,
        _ => {
            set_last_error("behavior must be 0 (StopEmitting) or 1 (StopEmittingAndClear)");
            return StatusCode::InvalidArgument;
        }
    };
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.stop_with(behavior);
        StatusCode::Ok
    })
}

/// Clear the particles and play from the start, with the same seed when
/// `keep_seed` is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_restart(
    entity: FfiEntity,
    backend: u8,
    keep_seed: FfiBool,
) -> StatusCode {
    let keep_seed = bool::from(keep_seed);
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.restart(keep_seed);
        StatusCode::Ok
    })
}

/// Remove every live particle without changing the playback state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_clear(entity: FfiEntity, backend: u8) -> StatusCode {
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.clear();
        StatusCode::Ok
    })
}

/// Advance the system by `seconds` now (from the start when `restart` is
/// set) and leave it paused.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_simulate(
    entity: FfiEntity,
    backend: u8,
    seconds: f32,
    restart: FfiBool,
) -> StatusCode {
    if !seconds.is_finite() || seconds < 0.0 {
        set_last_error("seconds must be finite and not negative");
        return StatusCode::InvalidArgument;
    }
    let restart = bool::from(restart);
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.simulate(seconds, restart);
        StatusCode::Ok
    })
}

/// Emit `count` particles on the next step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_emit(
    entity: FfiEntity,
    backend: u8,
    count: u32,
) -> StatusCode {
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.emit(count);
        StatusCode::Ok
    })
}

/// The emission overrides `params` selects, in the plane of a 2D system.
fn emit_params(params: &FfiParticleEmitParams) -> EmitParams<glam::Vec2> {
    let set = |bit: u32| params.flags & bit != 0;
    let mut emit = EmitParams::new();
    emit.position = set(EMIT_POSITION).then(|| params.position.truncate());
    emit.velocity = set(EMIT_VELOCITY).then(|| params.velocity.truncate());
    emit.lifetime = set(EMIT_LIFETIME).then_some(params.lifetime);
    emit.size = set(EMIT_SIZE).then_some(params.size);
    emit.rotation = set(EMIT_ROTATION).then_some(params.rotation);
    emit.angular_velocity = set(EMIT_ANGULAR_VELOCITY).then_some(params.angular_velocity);
    emit.color = set(EMIT_COLOR).then(|| {
        let color = params.color;
        glam::Vec4::new(color.r, color.g, color.b, color.a)
    });
    emit.apply_shape_to_position = set(EMIT_APPLY_SHAPE);
    emit
}

/// Emit `count` particles on the next step with the overrides `params`
/// selects.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_emit_with(
    entity: FfiEntity,
    backend: u8,
    count: u32,
    params: In<'_, FfiParticleEmitParams>,
) -> StatusCode {
    let params = match required(params) {
        Ok(params) => *params,
        Err(err) => return report("params", err),
    };
    if params.flags & !EMIT_KNOWN != 0 {
        set_last_error("params.flags has unknown bits");
        return StatusCode::InvalidArgument;
    }
    with_particle_system!(write_component_or_report, entity, backend, |system| {
        system.emit_with(count, emit_params(&params));
        StatusCode::Ok
    })
}
