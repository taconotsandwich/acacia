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

/// Bounce, dampen, and age the particle at `index` for the contact in `hit`.
///
/// Runs from the integration loop, before trail recording and the kill pass, so
/// a ribbon follows the bounced path and a particle whose `lifetime_loss`
/// retires it dies in the step it landed.
///
/// The reflection is `v' = v - (1 + bounce) * dot(v, n) * n`, computed in
/// [`glam::Vec3`] and projected back through [`ParticleVec::from_vec3`] so both
/// dimensions share one implementation (a 2D provider reports `z = 0`, which
/// truncates cleanly). `dampen` then scales the whole reflected velocity, and
/// `lifetime_loss` ages the particle by a fraction of its total lifetime.
///
/// No per-particle state is involved: every knob is per-effect and the contact
/// is consumed the moment the provider reports it, so nothing has to survive
/// the kill pass's swap-remove reordering.
fn apply_collision_response<V: ParticleVec>(
    particles: &mut ParticleBuffer<V>,
    index: usize,
    hit: &ParticleCollisionEvent,
    config: &CollisionConfig,
) {
    // [`CollisionProvider`] is a public trait and does not contract a
    // unit-length normal; the reflection is only correct for one that is.
    let normal = hit.normal.normalize_or_zero();
    let velocity = particles.velocities()[index].to_vec3();
    let reflected = velocity - normal * ((1.0 + config.bounce) * velocity.dot(normal));
    let retained = 1.0 - config.dampen.clamp(0.0, 1.0);

    particles.positions_mut()[index] = V::from_vec3(hit.position + normal * CONTACT_CLEARANCE);
    particles.velocities_mut()[index] = V::from_vec3(reflected * retained);

    let lifetime_loss = config.lifetime_loss.clamp(0.0, 1.0);
    if lifetime_loss > 0.0 {
        // Ageing the particle rather than shortening its lifetime keeps the
        // normalized lifetime that every over-lifetime curve samples
        // (`age / lifetime`) moving forward, and lets the kill pass at the end
        // of this step retire it on the same rule as old age.
        particles.ages_mut()[index] += lifetime_loss * particles.lifetimes()[index];
    }
}
