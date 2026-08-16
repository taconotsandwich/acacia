use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_component_or_report;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
#[cfg(feature = "acacia-particles2d")]
use acacia_vfx::emitter::ParticleSystem2D;
#[cfg(feature = "acacia-particles3d")]
use acacia_vfx::emitter::ParticleSystem3D;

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

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<ParticleSystem3D, _>(
        e,
        "entity has no ParticleSystem3D",
        |emitter| {
            unsafe { *out_playing = FfiBool::from(emitter.is_playing()) };
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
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

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<ParticleSystem2D, _>(
        e,
        "entity has no ParticleSystem2D",
        |emitter| {
            unsafe { *out_playing = FfiBool::from(emitter.is_playing()) };
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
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

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<ParticleSystem3D, _>(
        e,
        "entity has no ParticleSystem3D",
        |emitter| {
            unsafe { *out_count = emitter.particle_count() };
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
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

    let e = acacia_core::Entity::from(entity);
    read_component_or_report::<ParticleSystem2D, _>(
        e,
        "entity has no ParticleSystem2D",
        |emitter| {
            unsafe { *out_count = emitter.particle_count() };
            StatusCode::Ok
        },
    )
    .unwrap_or_else(|status| status)
}
