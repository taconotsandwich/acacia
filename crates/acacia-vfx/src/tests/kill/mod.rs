use super::*;
use acacia_core::{Vector2, Vector3};

#[test]
fn kill_expired_removes_aged_particles() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(4);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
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
    let mut buf = ParticleBuffer::<Vector2>::with_capacity(3);
    buf.push(Vector2::ZERO, Vector2::ZERO, 0.5);
    buf.push(Vector2::ZERO, Vector2::ZERO, 0.5);
    buf.push(Vector2::ZERO, Vector2::ZERO, 0.5);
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
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::ZERO, Vector3::ZERO, 0.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    let killed = kill_expired(&mut buf);
    assert_eq!(killed, 1);
    assert_eq!(buf.count(), 1);
    assert_eq!(buf.lifetimes()[0], 1.0);
}

#[test]
fn kill_expired_none_when_all_young() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.ages_mut()[0] = 0.5;
    buf.ages_mut()[1] = 0.9;
    assert_eq!(kill_expired(&mut buf), 0);
    assert_eq!(buf.count(), 2);
}

#[test]
fn kill_expired_with_events_captures_dying_particles() {
    // Two of four particles expire; each yields one event carrying the
    // particle's last position/velocity/lifetime.
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(4);
    buf.push(Vector3::new(0.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.push(Vector3::new(1.0, 0.0, 0.0), Vector3::new(2.0, 0.0, 0.0), 1.0);
    buf.push(Vector3::new(2.0, 0.0, 0.0), Vector3::ZERO, 1.0);
    buf.push(Vector3::new(3.0, 0.0, 0.0), Vector3::new(0.0, 4.0, 0.0), 1.0);
    // Age out particles 1 and 3.
    buf.ages_mut()[1] = 1.0;
    buf.ages_mut()[3] = 2.0;
    let mut events = Vec::new();
    let killed = kill_expired_with_events(&mut buf, &mut events);
    assert_eq!(killed, 2);
    assert_eq!(events.len(), 2);
    assert_eq!(buf.count(), 2);
    // Events captured the dying particles' state (order = discovery order).
    assert_eq!(events[0].position, Vector3::new(1.0, 0.0, 0.0));
    assert_eq!(events[0].velocity, Vector3::new(2.0, 0.0, 0.0));
    assert_eq!(events[1].position, Vector3::new(3.0, 0.0, 0.0));
    assert_eq!(events[1].velocity, Vector3::new(0.0, 4.0, 0.0));
    for e in &events {
        assert_eq!(e.lifetime, 1.0);
    }
}

#[test]
fn kill_expired_with_events_promotes_2d_to_vec3() {
    // 2D particles promote to Vector3 with z = 0 in the captured event.
    let mut buf = ParticleBuffer::<Vector2>::with_capacity(1);
    buf.push(Vector2::new(5.0, 6.0), Vector2::new(7.0, 8.0), 0.5);
    buf.ages_mut()[0] = 1.0;
    let mut events = Vec::new();
    assert_eq!(kill_expired_with_events(&mut buf, &mut events), 1);
    assert_eq!(events[0].position, Vector3::new(5.0, 6.0, 0.0));
    assert_eq!(events[0].velocity, Vector3::new(7.0, 8.0, 0.0));
}

#[test]
fn kill_expired_with_events_no_events_when_all_young() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(2);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.push(Vector3::ZERO, Vector3::ZERO, 1.0);
    buf.ages_mut()[0] = 0.5;
    buf.ages_mut()[1] = 0.9;
    let mut events = Vec::new();
    assert_eq!(kill_expired_with_events(&mut buf, &mut events), 0);
    assert!(events.is_empty());
    assert_eq!(buf.count(), 2);
}

#[test]
fn kill_distant_removes_far_particles() {
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(3);
    buf.push(Vector3::new(1.0, 0.0, 0.0), Vector3::ZERO, 10.0); // dist 1
    buf.push(Vector3::new(5.0, 0.0, 0.0), Vector3::ZERO, 10.0); // dist 5
    buf.push(Vector3::new(0.0, 3.0, 0.0), Vector3::ZERO, 10.0); // dist 3
    let killed = kill_distant(&mut buf, Vector3::ZERO, 2.0);
    assert_eq!(killed, 2);
    assert_eq!(buf.count(), 1);
    // The survivor is the one within 2.0 of the origin.
    assert!(buf.positions()[0].length() <= 2.0);
}

#[test]
fn kill_distant_non_positive_distance_is_noop() {
    let mut buf = ParticleBuffer::<Vector2>::with_capacity(2);
    buf.push(Vector2::new(100.0, 0.0), Vector2::ZERO, 10.0);
    buf.push(Vector2::new(0.0, 100.0), Vector2::ZERO, 10.0);
    assert_eq!(kill_distant(&mut buf, Vector2::ZERO, 0.0), 0);
    assert_eq!(kill_distant(&mut buf, Vector2::ZERO, -5.0), 0);
    assert_eq!(buf.count(), 2);
}

#[test]
fn kill_distant_respects_emitter_offset() {
    // Particle at (10,0,0); emitter at (9,0,0) => distance 1, within 2.
    let mut buf = ParticleBuffer::<Vector3>::with_capacity(1);
    buf.push(Vector3::new(10.0, 0.0, 0.0), Vector3::ZERO, 10.0);
    assert_eq!(kill_distant(&mut buf, Vector3::new(9.0, 0.0, 0.0), 2.0), 0);
    // Move emitter far away => the same particle is now distant.
    assert_eq!(kill_distant(&mut buf, Vector3::new(0.0, 0.0, 0.0), 2.0), 1);
    assert_eq!(buf.count(), 0);
}
