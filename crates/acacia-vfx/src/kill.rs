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

use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::events::ParticleDeathEvent;

/// Remove every particle whose `age >= lifetime`.
///
/// Iterates the live range, swap-removing expired particles in place. Returns
/// the number of particles killed. Particles with non-positive lifetime are
/// treated as already-expired (`age` starts at `0.0`, so `0.0 >= 0.0` kills
/// them on the frame they are spawned — matching the spec's `lifetime = 0`
/// degenerate case).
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
            out.push(ParticleDeathEvent {
                position: particles.positions()[i].to_vec3(),
                velocity: particles.velocities()[i].to_vec3(),
                lifetime: particles.lifetimes()[i],
            });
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
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};

    #[test]
    fn kill_expired_removes_aged_particles() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(4);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        // Age out particles 1 and 3 (>= lifetime).
        buf.ages_mut()[1] = 1.0;
        buf.ages_mut()[3] = 2.0;
        let killed = kill_expired(&mut buf);
        assert_eq!(killed, 2);
        assert_eq!(buf.count(), 2);
        // Every survivor is still young.
        for i in 0..buf.count() as usize {
            assert!(buf.ages()[i] < buf.lifetimes()[i]);
        }
    }

    #[test]
    fn kill_expired_handles_all_dead_without_oob() {
        // Every particle is expired; the loop must drain to zero, never
        // indexing past the shrinking live range.
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(3);
        buf.push(Vec2::ZERO, Vec2::ZERO, 0.5);
        buf.push(Vec2::ZERO, Vec2::ZERO, 0.5);
        buf.push(Vec2::ZERO, Vec2::ZERO, 0.5);
        for i in 0..3 {
            buf.ages_mut()[i] = 1.0;
        }
        let killed = kill_expired(&mut buf);
        assert_eq!(killed, 3);
        assert_eq!(buf.count(), 0);
    }

    #[test]
    fn kill_expired_zero_lifetime_dies_immediately() {
        // age starts at 0.0; 0.0 >= 0.0 so a zero-lifetime particle is dead.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 0.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        let killed = kill_expired(&mut buf);
        assert_eq!(killed, 1);
        assert_eq!(buf.count(), 1);
        assert_eq!(buf.lifetimes()[0], 1.0);
    }

    #[test]
    fn kill_expired_none_when_all_young() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.ages_mut()[0] = 0.5;
        buf.ages_mut()[1] = 0.9;
        assert_eq!(kill_expired(&mut buf), 0);
        assert_eq!(buf.count(), 2);
    }

    #[test]
    fn kill_expired_with_events_captures_dying_particles() {
        // Two of four particles expire; each yields one event carrying the
        // particle's last position/velocity/lifetime.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(4);
        buf.push(Vec3::new(0.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), 1.0);
        buf.push(Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(3.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.0), 1.0);
        // Age out particles 1 and 3.
        buf.ages_mut()[1] = 1.0;
        buf.ages_mut()[3] = 2.0;
        let mut events = Vec::new();
        let killed = kill_expired_with_events(&mut buf, &mut events);
        assert_eq!(killed, 2);
        assert_eq!(events.len(), 2);
        assert_eq!(buf.count(), 2);
        // Events captured the dying particles' state (order = discovery order).
        assert_eq!(events[0].position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(events[0].velocity, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(events[1].position, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(events[1].velocity, Vec3::new(0.0, 4.0, 0.0));
        for e in &events {
            assert_eq!(e.lifetime, 1.0);
        }
    }

    #[test]
    fn kill_expired_with_events_promotes_2d_to_vec3() {
        // 2D particles promote to Vec3 with z = 0 in the captured event.
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(1);
        buf.push(Vec2::new(5.0, 6.0), Vec2::new(7.0, 8.0), 0.5);
        buf.ages_mut()[0] = 1.0;
        let mut events = Vec::new();
        assert_eq!(kill_expired_with_events(&mut buf, &mut events), 1);
        assert_eq!(events[0].position, Vec3::new(5.0, 6.0, 0.0));
        assert_eq!(events[0].velocity, Vec3::new(7.0, 8.0, 0.0));
    }

    #[test]
    fn kill_expired_with_events_no_events_when_all_young() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.ages_mut()[0] = 0.5;
        buf.ages_mut()[1] = 0.9;
        let mut events = Vec::new();
        assert_eq!(kill_expired_with_events(&mut buf, &mut events), 0);
        assert!(events.is_empty());
        assert_eq!(buf.count(), 2);
    }

    #[test]
    fn kill_distant_removes_far_particles() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(3);
        buf.push(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, 10.0); // dist 1
        buf.push(Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO, 10.0); // dist 5
        buf.push(Vec3::new(0.0, 3.0, 0.0), Vec3::ZERO, 10.0); // dist 3
        let killed = kill_distant(&mut buf, Vec3::ZERO, 2.0);
        assert_eq!(killed, 2);
        assert_eq!(buf.count(), 1);
        // The survivor is the one within 2.0 of the origin.
        assert!(buf.positions()[0].length() <= 2.0);
    }

    #[test]
    fn kill_distant_non_positive_distance_is_noop() {
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(2);
        buf.push(Vec2::new(100.0, 0.0), Vec2::ZERO, 10.0);
        buf.push(Vec2::new(0.0, 100.0), Vec2::ZERO, 10.0);
        assert_eq!(kill_distant(&mut buf, Vec2::ZERO, 0.0), 0);
        assert_eq!(kill_distant(&mut buf, Vec2::ZERO, -5.0), 0);
        assert_eq!(buf.count(), 2);
    }

    #[test]
    fn kill_distant_respects_emitter_offset() {
        // Particle at (10,0,0); emitter at (9,0,0) => distance 1, within 2.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
        buf.push(Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO, 10.0);
        assert_eq!(kill_distant(&mut buf, Vec3::new(9.0, 0.0, 0.0), 2.0), 0);
        // Move emitter far away => the same particle is now distant.
        assert_eq!(kill_distant(&mut buf, Vec3::new(0.0, 0.0, 0.0), 2.0), 1);
        assert_eq!(buf.count(), 0);
    }
}
