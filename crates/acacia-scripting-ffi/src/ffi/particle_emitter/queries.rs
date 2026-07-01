use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::emitter::ParticleEmitter;
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::emitter::ParticleEmitter2D;

/// # Safety
///
/// `out_playing` must point to a valid, writable `FfiBool`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub unsafe extern "C" fn acacia_particle_emitter_is_playing(
    entity: FfiEntity,
    out_playing: *mut FfiBool,
) -> StatusCode {
    if out_playing.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter>(e) else {
            set_last_error("entity has no ParticleEmitter");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_playing = FfiBool::from(emitter.is_playing()) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_playing` must point to a valid, writable `FfiBool`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub unsafe extern "C" fn acacia_particle_emitter_2d_is_playing(
    entity: FfiEntity,
    out_playing: *mut FfiBool,
) -> StatusCode {
    if out_playing.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter2D>(e) else {
            set_last_error("entity has no ParticleEmitter2D");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_playing = FfiBool::from(emitter.is_playing()) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles3d")]
pub unsafe extern "C" fn acacia_particle_emitter_get_particle_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter>(e) else {
            set_last_error("entity has no ParticleEmitter");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_count = emitter.particle_count() };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_count` must point to a valid, writable `u32`. Must not be null.
#[no_mangle]
#[cfg(feature = "acacia-particles2d")]
pub unsafe extern "C" fn acacia_particle_emitter_2d_get_particle_count(
    entity: FfiEntity,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(emitter) = world.get_component::<ParticleEmitter2D>(e) else {
            set_last_error("entity has no ParticleEmitter2D");
            return StatusCode::ComponentNotFound;
        };
        unsafe { *out_count = emitter.particle_count() };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
