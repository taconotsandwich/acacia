use acacia_scripting_core::abi::{ArgError, Out, out_slice, slice};
use acacia_scripting_core::{FfiColor, FfiEntity, FfiParticle, StatusCode, report};
use acacia_vfx::Particle;

use super::access::{FfiVector, with_cpu_particle_system};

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
/// buffer with zero capacity only counts. CPU systems only.
///
/// # Safety
///
/// `out_particles` points to `capacity` writable records, or `capacity` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_particle_system_get_particles(
    entity: FfiEntity,
    system_kind: u8,
    out_particles: *mut FfiParticle,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `out_particles` as `capacity` writable records.
    let out_particles = match unsafe { out_slice(out_particles, capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_particles", err),
    };
    with_cpu_particle_system!(read_component_or_report, entity, system_kind, |system| {
        let live = system.live_particles();
        let count = live.len();
        for (slot, particle) in out_particles.iter_mut().zip(live) {
            slot.write(encode(&particle));
        }
        out_count.write(i32::try_from(count).unwrap_or(i32::MAX));
        StatusCode::Ok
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
pub unsafe extern "C" fn acacia_particle_system_set_particles(
    entity: FfiEntity,
    system_kind: u8,
    particles: *const FfiParticle,
    count: i32,
    out_written: Out<'_, i32>,
) -> StatusCode {
    // SAFETY: C# passes `particles` as `count` readable records.
    let written = match unsafe { slice(particles, count) } {
        Ok(written) => written,
        Err(err) => return report("particles", err),
    };
    with_cpu_particle_system!(write_component_or_report, entity, system_kind, |system| {
        let written = system.write_particles_from(written.iter().map(decode));
        out_written.write(i32::try_from(written).unwrap_or(i32::MAX));
        StatusCode::Ok
    })
}
