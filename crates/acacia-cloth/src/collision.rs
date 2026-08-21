use glam::Vec3;

use crate::cloth_data::{
    CapsuleColliderDef, ClothParticle, ClothSkinningCoefficient, SphereColliderDef,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct ContactProjection {
    pub particle_index: usize,
    pub collider_index: usize,
    pub normal: Vec3,
}

/// What resolving a contact takes beyond the collider being touched.
///
/// The three parts are one contact and not three: the skin thickness inflates
/// the collider, the vertex's own collision sphere inflates the particle, and
/// friction decides how much of the motion along the surface survives.
#[derive(Clone, Copy, Debug)]
pub struct ContactParams<'a> {
    /// Cloth skin thickness, added to every collider's radius.
    pub skin_thickness: f32,
    /// Share of the tangential motion a contact removes, 0..1.
    pub friction: f32,
    /// Per-vertex coefficients, index-aligned with the particles. A list
    /// shorter than the particles (empty, by default) leaves the rest of them
    /// without a collision sphere.
    pub coefficients: &'a [ClothSkinningCoefficient],
}

impl ContactParams<'_> {
    /// A frictionless contact with no per-vertex collision spheres: the only
    /// shape a contact had before either was read.
    pub fn skin(skin_thickness: f32) -> Self {
        Self {
            skin_thickness,
            friction: 0.0,
            coefficients: &[],
        }
    }
}

/// Radius of the collision sphere the vertex at `index` carries.
///
/// A vertex with no coefficient carries none. The radius inflates the particle
/// where the skin thickness inflates the collider, so the two add rather than
/// override. Zero, a negative value and `NaN` all read as no sphere — the safe
/// direction [`crate::generate::vertex_inv_mass`] takes for the same reason,
/// that a bad authored number must not silently shove a vertex across a level.
pub fn vertex_collision_radius(coefficients: &[ClothSkinningCoefficient], index: usize) -> f32 {
    match coefficients.get(index) {
        Some(coefficient) if coefficient.collision_sphere_distance > 0.0 => {
            coefficient.collision_sphere_distance
        }
        _ => 0.0,
    }
}

/// Damp the part of the motion that carried the particle along the surface.
///
/// Velocity is re-derived from `position - prev_position` at the end of every
/// substep, so removing tangential displacement here is what removes tangential
/// velocity — position-based friction, in the currency the solver already
/// speaks. A frictionless cloth returns before touching the particle, which is
/// what keeps its contacts bit-for-bit what they were before friction was read.
fn apply_contact_friction(particle: &mut ClothParticle, normal: Vec3, friction: f32) {
    if friction.is_nan() || friction <= 0.0 {
        return;
    }
    let motion = particle.position - particle.prev_position;
    let tangential = motion - normal * motion.dot(normal);
    particle.position -= tangential * friction.min(1.0);
}

/// Resolve particle-sphere collisions.
///
/// For each particle, if its distance to the sphere center is less than
/// `sphere.radius` plus the contact distance, push the particle to the surface
/// and rub off the tangential motion that brought it there.
pub fn solve_sphere_collisions(
    particles: &mut [ClothParticle],
    colliders: &[SphereColliderDef],
    params: ContactParams<'_>,
) {
    solve_sphere_collisions_inner(particles, colliders, params, None);
}

pub(crate) fn solve_sphere_collisions_recording(
    particles: &mut [ClothParticle],
    colliders: &[SphereColliderDef],
    params: ContactParams<'_>,
    contacts: &mut Vec<ContactProjection>,
) {
    solve_sphere_collisions_inner(particles, colliders, params, Some(contacts));
}

fn solve_sphere_collisions_inner(
    particles: &mut [ClothParticle],
    colliders: &[SphereColliderDef],
    params: ContactParams<'_>,
    mut contacts: Option<&mut Vec<ContactProjection>>,
) {
    for (index, p) in particles.iter_mut().enumerate() {
        if p.inv_mass == 0.0 {
            continue;
        }
        let vertex_radius = vertex_collision_radius(params.coefficients, index);
        for (collider_index, sphere) in colliders.iter().enumerate() {
            let to_particle = p.position - sphere.center;
            let dist = to_particle.length();
            let min_dist = sphere.radius + params.skin_thickness + vertex_radius;

            if dist < min_dist && dist > 1e-7 {
                let normal = to_particle / dist;
                p.position = sphere.center + normal * min_dist;
                apply_contact_friction(p, normal, params.friction);
                if let Some(contacts) = contacts.as_deref_mut() {
                    contacts.push(ContactProjection {
                        particle_index: index,
                        collider_index,
                        normal,
                    });
                }
            }
        }
    }
}

/// Resolve particle-capsule collisions.
///
/// A capsule is defined by a line segment (start, end) and a radius. For each
/// particle, project it onto the segment, compute the distance to the closest
/// point, and push the particle out if it falls within the contact distance.
pub fn solve_capsule_collisions(
    particles: &mut [ClothParticle],
    colliders: &[CapsuleColliderDef],
    params: ContactParams<'_>,
) {
    solve_capsule_collisions_inner(particles, colliders, params, None);
}

pub(crate) fn solve_capsule_collisions_recording(
    particles: &mut [ClothParticle],
    colliders: &[CapsuleColliderDef],
    params: ContactParams<'_>,
    contacts: &mut Vec<ContactProjection>,
) {
    solve_capsule_collisions_inner(particles, colliders, params, Some(contacts));
}

fn solve_capsule_collisions_inner(
    particles: &mut [ClothParticle],
    colliders: &[CapsuleColliderDef],
    params: ContactParams<'_>,
    mut contacts: Option<&mut Vec<ContactProjection>>,
) {
    for (index, p) in particles.iter_mut().enumerate() {
        if p.inv_mass == 0.0 {
            continue;
        }
        let vertex_radius = vertex_collision_radius(params.coefficients, index);
        for (collider_index, capsule) in colliders.iter().enumerate() {
            let seg = capsule.end - capsule.start;
            let seg_len_sq = seg.length_squared();

            // Degenerate capsule (zero-length segment) -> treat as sphere
            let closest = if seg_len_sq < 1e-7 {
                capsule.start
            } else {
                let t = (p.position - capsule.start).dot(seg) / seg_len_sq;
                let t = t.clamp(0.0, 1.0);
                capsule.start + seg * t
            };

            let to_particle = p.position - closest;
            let dist = to_particle.length();
            let min_dist = capsule.radius + params.skin_thickness + vertex_radius;

            if dist < min_dist && dist > 1e-7 {
                let normal = to_particle / dist;
                p.position = closest + normal * min_dist;
                apply_contact_friction(p, normal, params.friction);
                if let Some(contacts) = contacts.as_deref_mut() {
                    contacts.push(ContactProjection {
                        particle_index: index,
                        collider_index,
                        normal,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/collision/mod.rs"]
mod tests;
