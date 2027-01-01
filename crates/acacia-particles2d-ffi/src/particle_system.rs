//! FFI exports for the 2D particle systems (`acacia_particle_system2d_*`).
//!
//! One ABI serves both 2D components: every entry point takes the system's
//! `backend` (`1` [`CpuParticleSystem2D`], `2` [`GpuParticleSystem2D`]),
//! and vectors cross as a `Vector3`, of which the system uses `x` and `y`.
//!
//! Authored fields round-trip as one [`FfiParticleSystem`]; the setter
//! updates them in place and never inserts the component. Playback,
//! emission, parameters and (on a CPU system) the live particles each
//! have their own entry points, and the death, collision and finished events
//! drain through per-frame readers (`particle_events`).
//!
//! [`CpuParticleSystem2D`]: acacia_particles2d::CpuParticleSystem2D
//! [`GpuParticleSystem2D`]: acacia_particles2d::GpuParticleSystem2D
//! [`FfiParticleSystem`]: acacia_scripting_core::FfiParticleSystem

use acacia_ffi_abi::{IdIn, In, Out};
use acacia_particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
use acacia_rendering_ffi::particle_system::{
    ParticleSystemMeta, particle_system_clear, particle_system_clear_parameters, particle_system_emit,
    particle_system_emit_with, particle_system_get, particle_system_get_clock, particle_system_get_parameter,
    particle_system_get_particles, particle_system_get_status, particle_system_has_parameter, particle_system_pause,
    particle_system_play, particle_system_reset_parameter, particle_system_restart, particle_system_set,
    particle_system_set_clock, particle_system_set_parameter, particle_system_set_particles, particle_system_simulate,
    particle_system_simulate_step2d, particle_system_stop,
};
use acacia_scripting_core::{
    FfiBool, FfiEntity, FfiParticle, FfiParticleEmitParams, FfiParticleParameterValue, FfiParticleSystem,
    FfiParticleSystemStatus, FfiVec3, StatusCode,
};

const META: ParticleSystemMeta = ParticleSystemMeta {
    cpu_missing: "entity has no CpuParticleSystem2D",
    gpu_missing: "entity has no GpuParticleSystem2D",
    unknown_backend: "backend must be 1 (CpuParticleSystem2D) or 2 (GpuParticleSystem2D)",
};

/// Read a particle system's authored fields.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_get(
    entity: FfiEntity,
    backend: u8,
    out: Out<'_, FfiParticleSystem>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_get::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, out)
    })
}

/// Update a particle system's authored fields in place, keeping its live
/// particles and playback. Never inserts the component: a missing system is
/// reported.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_set(
    entity: FfiEntity,
    backend: u8,
    data: In<'_, FfiParticleSystem>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_set::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, data)
    })
}

/// Read a particle system's state, live particle count and playback time.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_get_status(
    entity: FfiEntity,
    backend: u8,
    out: Out<'_, FfiParticleSystemStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_get_status::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, out)
    })
}

/// Write the name of the clock that drives the system into `out_ptr`;
/// `out_len` receives its length in bytes.
///
/// # Safety
///
/// `out_ptr` points to `out_cap` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_get_clock(
    entity: FfiEntity,
    backend: u8,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds the `out_ptr` / `out_cap` contract.
        unsafe {
            particle_system_get_clock::<CpuParticleSystem2D, GpuParticleSystem2D>(
                &META, entity, backend, out_ptr, out_cap, out_len,
            )
        }
    })
}

/// Drive the system by the clock named `name_ptr` (UTF-8, `name_len` bytes).
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_set_clock(
    entity: FfiEntity,
    backend: u8,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds the `name_ptr` / `name_len` contract.
        unsafe {
            particle_system_set_clock::<CpuParticleSystem2D, GpuParticleSystem2D>(
                &META, entity, backend, name_ptr, name_len,
            )
        }
    })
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `name` / `len` contract.
        unsafe {
            particle_system_set_parameter::<CpuParticleSystem2D, GpuParticleSystem2D>(
                &META, entity, backend, name, len, value,
            )
        }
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `name` / `len` contract.
        unsafe {
            particle_system_get_parameter::<CpuParticleSystem2D, GpuParticleSystem2D>(
                &META, entity, backend, name, len, out,
            )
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `name` / `len` contract.
        unsafe {
            particle_system_has_parameter::<CpuParticleSystem2D, GpuParticleSystem2D>(
                &META, entity, backend, name, len, out_has,
            )
        }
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `name` / `len` contract.
        unsafe {
            particle_system_reset_parameter::<CpuParticleSystem2D, GpuParticleSystem2D>(
                &META,
                entity,
                backend,
                name,
                len,
                out_removed,
            )
        }
    })
}

/// Drop every parameter override on this instance, so every parameter reads
/// its effect default again.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_clear_parameters(entity: FfiEntity, backend: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_clear_parameters::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend)
    })
}

/// Copy up to `capacity` live particles (world space) into `out_particles`;
/// `out_count` receives the live count, which may exceed `capacity`. A null
/// buffer with zero capacity only counts. CPU systems only.
///
/// # Safety
///
/// `out_particles` points to `capacity` writable records, or `capacity` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_get_particles(
    entity: FfiEntity,
    backend: u8,
    out_particles: *mut FfiParticle,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `out_particles` / `capacity` contract.
        unsafe {
            particle_system_get_particles::<CpuParticleSystem2D>(
                &META,
                entity,
                backend,
                out_particles,
                capacity,
                out_count,
            )
        }
    })
}

/// Replace the live particles with `count` particles (world space). Living
/// particles keep their random seeds; written colors, sizes and rotations
/// become their start values. `out_written`, when not null, receives how
/// many particles the pool kept (at most its capacity). CPU systems only.
///
/// # Safety
///
/// `particles` points to `count` readable records, or `count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system2d_set_particles(
    entity: FfiEntity,
    backend: u8,
    particles: *const FfiParticle,
    count: i32,
    out_written: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `particles` / `count` contract.
        unsafe {
            particle_system_set_particles::<CpuParticleSystem2D>(&META, entity, backend, particles, count, out_written)
        }
    })
}

/// Start or resume playing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_play(entity: FfiEntity, backend: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| particle_system_play::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend))
}

/// Freeze the system, keeping its particles.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_pause(entity: FfiEntity, backend: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| particle_system_pause::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend))
}

/// Stop emitting: `behavior` 0 lets the live particles finish, 1 clears
/// them.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_stop(entity: FfiEntity, backend: u8, behavior: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_stop::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, behavior)
    })
}

/// Clear the particles and play from the start, with the same seed when
/// `keep_seed` is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_restart(entity: FfiEntity, backend: u8, keep_seed: FfiBool) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_restart::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, keep_seed)
    })
}

/// Remove every live particle without changing the playback state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_clear(entity: FfiEntity, backend: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| particle_system_clear::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend))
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
    acacia_ffi_abi::guard(|| {
        particle_system_simulate::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, seconds, restart)
    })
}

/// Advance the system by `dt` seconds of frame time with the effect
/// `effect` (16 asset id bytes), the emitter at `position` and turned by `rotation` radians:
/// the standalone step, outside the engine's simulate systems. The effect
/// must already be loaded.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_simulate_step(
    entity: FfiEntity,
    backend: u8,
    effect: IdIn<'_>,
    dt: f32,
    position: FfiVec3,
    rotation: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_simulate_step2d::<CpuParticleSystem2D, GpuParticleSystem2D>(
            &META, entity, backend, effect, dt, position, rotation,
        )
    })
}

/// Emit `count` particles on the next step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_particle_system2d_emit(entity: FfiEntity, backend: u8, count: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        particle_system_emit::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, count)
    })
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
    acacia_ffi_abi::guard(|| {
        particle_system_emit_with::<CpuParticleSystem2D, GpuParticleSystem2D>(&META, entity, backend, count, params)
    })
}
