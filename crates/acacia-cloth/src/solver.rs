use glam::Vec3;

use crate::cloth_data::{
    CapsuleColliderDef, ClothData, ClothParticle, DistanceConstraint, SphereColliderDef,
};
use crate::collision::{
    ContactParams, ContactProjection, solve_capsule_collisions_recording,
    solve_sphere_collisions_recording,
};
use crate::self_collision::solve_self_collisions;

use self::bend::solve_bend_constraints;

mod bend;

/// Run one simulation step with the given substep count.
///
/// Implements the Position-Based Dynamics (PBD) algorithm:
/// 1. Apply external forces (gravity + external_acceleration)
/// 2. Solve stretch constraints (Gauss-Seidel)
/// 3. Solve bend constraints
/// 4. Solve contacts (cloth against itself, then capsule + sphere)
/// 5. Update velocities from position delta
pub fn simulate(cloth: &mut ClothData, dt: f32) {
    let substeps = cloth.solver_frequency.max(1);
    let sub_dt = dt / substeps as f32;
    let capsule_velocities = capsule_collider_velocities(
        &cloth.resolved_capsules,
        &cloth.previous_resolved_capsules,
        dt,
    );
    let sphere_velocities = sphere_collider_velocities(
        &cloth.resolved_spheres,
        &cloth.previous_resolved_spheres,
        dt,
    );
    let mut capsule_contacts = Vec::new();
    let mut sphere_contacts = Vec::new();

    for _ in 0..substeps {
        // 1. Apply external forces
        let accel = if cloth.use_gravity {
            cloth.gravity
        } else {
            Vec3::ZERO
        } + cloth.external_acceleration;

        for p in &mut cloth.particles {
            if p.inv_mass == 0.0 {
                continue;
            }
            p.velocity += accel * sub_dt;
            p.velocity *= 1.0 - cloth.damping;
            p.prev_position = p.position;
            p.position += p.velocity * sub_dt;
        }

        // 2. Solve stretch constraints (Gauss-Seidel)
        solve_distance_constraints(
            &mut cloth.particles,
            &cloth.stretch_constraints,
            cloth.stretch_stiffness,
        );

        // 3. Solve bend constraints
        solve_bend_constraints(
            &mut cloth.particles,
            &cloth.bend_constraints,
            cloth.bend_stiffness,
        );

        // 4. Solve contacts. The cloth meets itself first, so a body collider
        //    gets the last word on being penetrated.
        solve_self_collisions(&mut cloth.particles, cloth.self_collision_distance);
        let contact = ContactParams {
            skin_thickness: cloth.world_collision_distance,
            friction: cloth.friction,
            coefficients: &cloth.coefficients,
        };
        capsule_contacts.clear();
        sphere_contacts.clear();
        solve_capsule_collisions_recording(
            &mut cloth.particles,
            &cloth.resolved_capsules,
            contact,
            &mut capsule_contacts,
        );
        solve_sphere_collisions_recording(
            &mut cloth.particles,
            &cloth.resolved_spheres,
            contact,
            &mut sphere_contacts,
        );

        // 5. Update velocities from position delta
        let inv_sub_dt = if sub_dt > 1e-7 { 1.0 / sub_dt } else { 0.0 };
        for p in &mut cloth.particles {
            if p.inv_mass == 0.0 {
                continue;
            }
            p.velocity = (p.position - p.prev_position) * inv_sub_dt;
        }
        clamp_contact_velocities(&mut cloth.particles, &capsule_contacts, &capsule_velocities);
        clamp_contact_velocities(&mut cloth.particles, &sphere_contacts, &sphere_velocities);
    }
}

fn capsule_collider_velocities(
    current: &[CapsuleColliderDef],
    previous: &[CapsuleColliderDef],
    dt: f32,
) -> Vec<Vec3> {
    if dt <= 1e-7 || current.len() != previous.len() {
        return vec![Vec3::ZERO; current.len()];
    }
    let scale = 0.5 / dt;
    current
        .iter()
        .zip(previous)
        .map(|(current, previous)| {
            ((current.start - previous.start) + (current.end - previous.end)) * scale
        })
        .collect()
}

fn sphere_collider_velocities(
    current: &[SphereColliderDef],
    previous: &[SphereColliderDef],
    dt: f32,
) -> Vec<Vec3> {
    if dt <= 1e-7 || current.len() != previous.len() {
        return vec![Vec3::ZERO; current.len()];
    }
    let inv_dt = 1.0 / dt;
    current
        .iter()
        .zip(previous)
        .map(|(current, previous)| (current.center - previous.center) * inv_dt)
        .collect()
}

fn clamp_contact_velocities(
    particles: &mut [ClothParticle],
    contacts: &[ContactProjection],
    collider_velocities: &[Vec3],
) {
    for contact in contacts {
        let particle = &mut particles[contact.particle_index];
        let collider_velocity = collider_velocities[contact.collider_index];
        let excess = (particle.velocity - collider_velocity).dot(contact.normal);
        if excess > 0.0 {
            particle.velocity -= contact.normal * excess;
        }
    }
}

/// Solve distance (stretch) constraints using Gauss-Seidel iteration.
///
/// For each constraint, moves the two particles toward their rest distance,
/// weighted by their inverse masses. Pinned particles (inv_mass = 0) are
/// not moved.
fn solve_distance_constraints(
    particles: &mut [ClothParticle],
    constraints: &[DistanceConstraint],
    stiffness: f32,
) {
    if stiffness < 1e-7 {
        return;
    }

    for c in constraints {
        let p1_pos = particles[c.p1].position;
        let p2_pos = particles[c.p2].position;
        let p1_inv_mass = particles[c.p1].inv_mass;
        let p2_inv_mass = particles[c.p2].inv_mass;

        let delta = p2_pos - p1_pos;
        let dist = delta.length();
        if dist < 1e-7 {
            continue;
        }

        let w = p1_inv_mass + p2_inv_mass;
        if w < 1e-7 {
            continue;
        }

        let correction = delta * (1.0 - c.rest_length / dist);
        let s = stiffness;

        particles[c.p1].position += correction * (p1_inv_mass / w) * s;
        particles[c.p2].position -= correction * (p2_inv_mass / w) * s;
    }
}

fn shortest_signed_angle_difference(current_angle: f32, rest_angle: f32) -> f32 {
    let difference = (current_angle - rest_angle).rem_euclid(std::f32::consts::TAU);
    if difference > std::f32::consts::PI {
        difference - std::f32::consts::TAU
    } else {
        difference
    }
}

#[cfg(test)]
#[path = "tests/solver/bend_tests/mod.rs"]
mod bend_tests;

#[cfg(test)]
#[path = "tests/solver/contact_velocity_tests/mod.rs"]
mod contact_velocity_tests;

#[cfg(test)]
#[path = "tests/solver/mod.rs"]
mod tests;
