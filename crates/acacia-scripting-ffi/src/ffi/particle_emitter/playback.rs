use acacia_scripting_core::ffi::access::write_component_or_report;
use acacia_scripting_core::{FfiEntity, StatusCode};
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::ParticleSystem2D;
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::ParticleSystem3D;
use acacia_vfx::StopBehavior;

#[cfg(feature = "acacia-particles3d")]
fn with_emitter_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ParticleSystem3D),
{
    let e = acacia_core::Entity::from(entity);
    write_component_or_report::<ParticleSystem3D, _>(
        e,
        "entity has no ParticleSystem3D",
        |emitter| {
            f(emitter);
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}

#[cfg(feature = "acacia-particles2d")]
fn with_emitter2d_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ParticleSystem2D),
{
    let e = acacia_core::Entity::from(entity);
    write_component_or_report::<ParticleSystem2D, _>(
        e,
        "entity has no ParticleSystem2D",
        |emitter| {
            f(emitter);
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}

/// Transition the emitter to the playing state.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_play(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.play())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_play(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.play())
}

/// Pause the emitter, retaining its live particles.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_pause(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.pause())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_pause(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.pause())
}

/// Stop the emitter and clear all live particles.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_stop(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| {
        emitter.stop_with(StopBehavior::StopEmittingAndClear)
    })
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_stop(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| {
        emitter.stop_with(StopBehavior::StopEmittingAndClear)
    })
}

/// Clear particles, reset playback time, and start playing again.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_restart(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.restart(false))
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_restart(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.restart(false))
}

/// Queue `count` particles to spawn on the next simulate step.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_emit(entity: FfiEntity, count: u32) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.emit(count))
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_emit(entity: FfiEntity, count: u32) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.emit(count))
}

/// Clear all live particles from the emitter.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_clear(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.clear())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_clear(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.clear())
}
