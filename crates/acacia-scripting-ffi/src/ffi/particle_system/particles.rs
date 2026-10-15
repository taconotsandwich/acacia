use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiColor, FfiEntity, FfiParticle, StatusCode};
use acacia_vfx::{Particle, ParticleAccessError};

use super::access::{null_pointer, with_particle_system, FfiVector};

fn access_error(error: ParticleAccessError) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

fn encode<V: FfiVector>(particle: &Particle<V>) -> FfiParticle {
    let color = particle.color;
    FfiParticle {
        position: particle.position.to_ffi(),
        velocity: particle.velocity.to_ffi(),
        color: FfiColor {
            r: color.x,
            g: color.y,
            b: color.z,
            a: color.w,
        },
        age: particle.age,
        lifetime: particle.lifetime,
        size: particle.size,
        rotation: particle.rotation,
        angular_velocity: particle.angular_velocity,
    }
}

fn decode<V: FfiVector>(particle: &FfiParticle) -> Particle<V> {
    let mut out = Particle::new(
        V::from_ffi(particle.position),
        V::from_ffi(particle.velocity),
        particle.lifetime,
    );
    let color = particle.color;
    out.color = glam::Vec4::new(color.r, color.g, color.b, color.a);
    out.age = particle.age;
    out.size = particle.size;
    out.rotation = particle.rotation;
    out.angular_velocity = particle.angular_velocity;
    out
}

/// Copy up to `capacity` live particles (world space) into `out_particles`;
/// `out_count` receives the live count, which may exceed `capacity`. A null
/// buffer with zero capacity only counts. CPU backend only.
///
/// # Safety
///
/// `out_particles` must point to `capacity` writable `FfiParticle`s when
/// `capacity > 0`, and `out_count` to a writable `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_get_particles(
    entity: FfiEntity,
    dimension: u8,
    out_particles: *mut FfiParticle,
    capacity: i32,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() || capacity < 0 || (out_particles.is_null() && capacity > 0) {
        return null_pointer();
    }
    with_particle_system!(read_component_or_report, entity, dimension, |system| {
        let mut live = Vec::new();
        if let Err(error) = system.read_particles(&mut live) {
            return access_error(error);
        }
        let copied = live.len().min(capacity as usize);
        for (index, particle) in live.iter().take(copied).enumerate() {
            unsafe { *out_particles.add(index) = encode(particle) };
        }
        unsafe { *out_count = i32::try_from(live.len()).unwrap_or(i32::MAX) };
        StatusCode::Ok
    })
}

/// Replace the live particles with `count` particles (world space). Living
/// particles keep their random seeds; written colors, sizes and rotations
/// become their start values. `out_written`, when not null, receives how
/// many particles the pool kept (at most its capacity). CPU backend only.
///
/// # Safety
///
/// `particles` must point to `count` readable `FfiParticle`s when
/// `count > 0`, and `out_written` to a writable `i32` or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_particle_system_set_particles(
    entity: FfiEntity,
    dimension: u8,
    particles: *const FfiParticle,
    count: i32,
    out_written: *mut i32,
) -> StatusCode {
    if count < 0 || (particles.is_null() && count > 0) {
        return null_pointer();
    }
    let written: &[FfiParticle] = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(particles, count as usize) }
    };
    with_particle_system!(write_component_or_report, entity, dimension, |system| {
        let decoded: Vec<_> = written.iter().map(decode).collect();
        match system.write_particles(&decoded) {
            Ok(written) => {
                if !out_written.is_null() {
                    unsafe { *out_written = i32::try_from(written).unwrap_or(i32::MAX) };
                }
                StatusCode::Ok
            }
            Err(error) => access_error(error),
        }
    })
}
