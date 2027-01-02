//! Dimension-neutral helpers shared by both 2D and 3D Rapier backends.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;

/// Pack an [`Entity`] into a compact `u64` key preserving generation + index.
#[inline]
pub fn entity_to_u64(e: Entity) -> u64 {
    ((e.generation() as u64) << 32) | (e.index() as u64)
}

/// Unpack a `u64` key produced by [`entity_to_u64`] back into an [`Entity`].
#[inline]
pub fn entity_from_u64(v: u64) -> Entity {
    Entity::new(v as u32, (v >> 32) as u32)
}

/// Canonical unordered entity pair key (smaller raw `u64` first).
#[inline]
pub fn pair_key(a: Entity, b: Entity) -> [u64; 2] {
    let ra = entity_to_u64(a);
    let rb = entity_to_u64(b);
    if ra <= rb { [ra, rb] } else { [rb, ra] }
}

/// Canonicalize two entities in ascending [`entity_to_u64`] order.
#[inline]
pub fn ordered_pair(a: Entity, b: Entity) -> (Entity, Entity) {
    if entity_to_u64(a) <= entity_to_u64(b) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Combine two scalar depenetration components along one axis by keeping the
/// component with greater magnitude (preserving sign; `a` wins ties).
#[inline]
pub fn max_toward(a: f32, b: f32) -> f32 {
    if a.abs() >= b.abs() { a } else { b }
}

/// Apply optional angular/linear limits and motor configuration to a Rapier joint.
pub fn configure_joint_limits_and_motor<J>(
    joint: &mut J,
    limits: &Option<(f32, f32)>,
    motor: &Option<acacia_physics_core::JointMotor>,
    set_limits: impl FnOnce(&mut J, [f32; 2]),
    set_motor: impl FnOnce(&mut J, f32, f32, f32, f32),
    set_max_force: impl FnOnce(&mut J, f32),
) {
    if let Some((min, max)) = limits {
        set_limits(joint, [*min, *max]);
    }
    if let Some(m) = motor {
        set_motor(joint, m.target_position, m.target_velocity, m.stiffness, m.damping);
        set_max_force(joint, m.max_force);
    }
}
