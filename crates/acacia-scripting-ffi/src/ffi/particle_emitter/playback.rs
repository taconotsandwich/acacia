use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::emitter::ParticleEmitter;
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::emitter::ParticleEmitter2D;

#[cfg(feature = "acacia-particles3d")]
fn with_emitter_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ParticleEmitter),
{
    match with_world_mut(|world: &mut World| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component_mut::<ParticleEmitter>(e) else {
            set_last_error("entity has no ParticleEmitter");
            return StatusCode::ComponentNotFound;
        };
        f(emitter);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(feature = "acacia-particles2d")]
fn with_emitter2d_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut ParticleEmitter2D),
{
    match with_world_mut(|world: &mut World| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component_mut::<ParticleEmitter2D>(e) else {
            set_last_error("entity has no ParticleEmitter2D");
            return StatusCode::ComponentNotFound;
        };
        f(emitter);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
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
    with_emitter_mut(entity, |emitter| emitter.stop())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_stop(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.stop())
}

/// Clear particles, reset playback time, and start playing again.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub extern "C" fn acacia_particle_emitter_restart(entity: FfiEntity) -> StatusCode {
    with_emitter_mut(entity, |emitter| emitter.restart())
}

#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub extern "C" fn acacia_particle_emitter_2d_restart(entity: FfiEntity) -> StatusCode {
    with_emitter2d_mut(entity, |emitter| emitter.restart())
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
