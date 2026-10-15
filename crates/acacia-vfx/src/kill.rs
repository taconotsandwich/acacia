//! Particle death: age-based and distance-based removal via swap-remove.
//!
//! Both routines run *after* modifier application (ages have already been
//! advanced for the frame) and use the buffer's O(1)
//! [`swap_remove`](ParticleBuffer::swap_remove). Because swap-remove moves the
//! last live particle into the freed slot, the loop must re-check the slot it
//! just filled rather than advancing — see the `while` loops below.
//!
//! Each routine returns the number of particles it removed. The plain
//! [`kill_expired`] is the allocation-free hot path used when death events are
//! disabled (the common case). When an effect opts into death events,
//! [`kill_expired_with_events`] captures each dying particle's
//! `(position, velocity, lifetime)` *before* the swap-remove and pushes a
//! [`ParticleDeathEvent`] into a caller-supplied buffer.

#[cfg(test)]
use crate::buffer::{ParticleBuffer, ParticleVec};
#[cfg(test)]
use crate::events::ParticleDeathEvent;

/// Remove every particle whose `age >= lifetime`.
///
/// Iterates the live range, swap-removing expired particles in place. Returns
/// the number of particles killed. Particles with non-positive lifetime are
/// treated as already-expired (`age` starts at `0.0`, so `0.0 >= 0.0` kills
/// them on the frame they are spawned — matching the spec's `lifetime = 0`
/// degenerate case).
#[cfg(test)]
pub fn kill_expired<V: ParticleVec>(particles: &mut ParticleBuffer<V>) -> u32 {
    let mut killed = 0;
    let mut i = 0;
    // `count()` is re-read each iteration because swap_remove shrinks it.
    while i < particles.count() as usize {
        // Read age/lifetime by index; both slices are bounded to the live range.
        if particles.ages()[i] >= particles.lifetimes()[i] {
            particles.swap_remove(i as u32);
            killed += 1;
            // Do not increment `i`: the swapped-in particle now occupies slot
            // `i` and still needs checking.
        } else {
            i += 1;
        }
    }
    killed
}

/// Remove every particle whose `age >= lifetime`, recording a
/// [`ParticleDeathEvent`] for each into `out`.
///
/// Identical removal semantics to [`kill_expired`], but the dying particle's
/// final `(position, velocity, lifetime)` is captured *before* the swap-remove
/// overwrites its slot. Positions/velocities are promoted to [`Vec3`](glam::Vec3)
/// via [`ParticleVec::to_vec3`] (identity for 3D, `z = 0` for 2D) so a single
/// event type serves both dimensions. Returns the number of particles killed
/// (equal to the number of events pushed).
///
/// Only call this when death events are enabled; the plain [`kill_expired`]
/// avoids the per-particle event capture for the common disabled case.
#[cfg(test)]
pub fn kill_expired_with_events<V: ParticleVec>(
    particles: &mut ParticleBuffer<V>,
    out: &mut Vec<ParticleDeathEvent>,
) -> u32 {
    let mut killed = 0;
    let mut i = 0;
    while i < particles.count() as usize {
        if particles.ages()[i] >= particles.lifetimes()[i] {
            // Capture the dying particle's final state before swap_remove moves
            // the last live particle into slot `i`.
            out.push(ParticleDeathEvent::new(
                particles.positions()[i].to_vec3(),
                particles.velocities()[i].to_vec3(),
                particles.lifetimes()[i],
            ));
            particles.swap_remove(i as u32);
            killed += 1;
        } else {
            i += 1;
        }
    }
    killed
}

/// Remove every particle farther than `max_distance` from `emitter_pos`.
///
/// Distance is measured from the emitter's world position to the particle's
/// world position. Returns the number of particles killed. A non-positive or
/// non-finite `max_distance` is treated as "no limit" and removes nothing
/// (callers gate on `Some(max_distance)` to opt in).
#[cfg(test)]
pub fn kill_distant<V: ParticleVec>(
    particles: &mut ParticleBuffer<V>,
    emitter_pos: V,
    max_distance: f32,
) -> u32 {
    if max_distance <= 0.0 || !max_distance.is_finite() {
        return 0;
    }
    let mut killed = 0;
    let mut i = 0;
    while i < particles.count() as usize {
        // Offset from emitter to particle (`ParticleVec` has no `-`, so add the
        // negated emitter position).
        let offset = particles.positions()[i] + emitter_pos * -1.0;
        if offset.length() > max_distance {
            particles.swap_remove(i as u32);
            killed += 1;
        } else {
            i += 1;
        }
    }
    killed
}

#[cfg(test)]
#[path = "tests/kill/mod.rs"]
mod tests;
