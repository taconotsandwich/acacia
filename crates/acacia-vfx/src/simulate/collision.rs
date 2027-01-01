use acacia_core::engine::ToGlam;
use glam::Vec3;

use crate::events::{CollisionConfig, CollisionHit};

// ---------------------------------------------------------------------------
// Contact response
// ---------------------------------------------------------------------------

/// How far outside the surface a bounced particle is placed at its contact.
///
/// The reflected velocity only carries the particle away on the *next* step, so
/// one left exactly on the contact plane spends the rest of this step touching
/// geometry, and float rounding — not the simulation — decides whether the next
/// swept segment starts inside it. A millimetre of clearance along the normal
/// keeps the particle honestly outside without opening a visible gap.
const CONTACT_CLEARANCE: f32 = 1.0e-3;

/// The world-space position and velocity of a particle bouncing off `hit`
/// with world-space `velocity`.
///
/// The reflection is `v' = v - (1 + bounce) * dot(v, n) * n`, then `dampen`
/// scales the whole reflected velocity. Every knob is per-effect, so nothing
/// has to survive the kill pass's swap-remove reordering.
pub(super) fn bounce(hit: &CollisionHit, velocity: Vec3, config: &CollisionConfig) -> (Vec3, Vec3) {
    // [`CollisionProvider`] is a public trait and does not contract a
    // unit-length normal; the reflection is only correct for one that is.
    let normal = hit.normal.to_glam().normalize_or_zero();
    let reflected = velocity - normal * ((1.0 + config.bounce) * velocity.dot(normal));
    let retained = 1.0 - config.dampen.clamp(0.0, 1.0);
    (
        (hit.position.to_glam() + normal * CONTACT_CLEARANCE),
        reflected * retained,
    )
}
