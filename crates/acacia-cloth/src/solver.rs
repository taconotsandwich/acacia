use glam::Vec3;

use crate::cloth_data::{
    BendConstraint, CapsuleColliderDef, ClothData, ClothParticle, DistanceConstraint,
    SphereColliderDef,
};
use crate::collision::{
    solve_capsule_collisions_recording, solve_sphere_collisions_recording, ContactParams,
    ContactProjection,
};
use crate::constraint::measure_dihedral;
use crate::self_collision::solve_self_collisions;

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

/// Solve bend constraints using dihedral angle correction.
///
/// Adjusts positions of the opposite vertices (p3 and p4) to maintain the
/// rest dihedral angle along the shared edge (p1, p2).
fn solve_bend_constraints(
    particles: &mut [ClothParticle],
    constraints: &[BendConstraint],
    stiffness: f32,
) {
    if stiffness < 1e-7 {
        return;
    }

    for c in constraints {
        let e1 = particles[c.p1].position;
        let e2 = particles[c.p2].position;
        let p3 = particles[c.p3].position;
        let p4 = particles[c.p4].position;

        let Some(dihedral) = measure_dihedral(e1, e2, p3, p4) else {
            continue;
        };

        let angle_diff = shortest_signed_angle_difference(dihedral.angle, c.rest_angle);
        if angle_diff.abs() < 1e-6 {
            continue;
        }

        // Apply correction to the two opposite vertices (p3 and p4)
        // Move them along the triangle normals to reduce the angle difference
        let correction_magnitude = angle_diff * stiffness * 0.5;

        let w3 = particles[c.p3].inv_mass;
        let w4 = particles[c.p4].inv_mass;
        let total_w = w3 + w4;
        if total_w < 1e-7 {
            continue;
        }

        particles[c.p3].position -= dihedral.normal1 * correction_magnitude * (w3 / total_w);
        particles[c.p4].position += dihedral.normal2 * correction_magnitude * (w4 / total_w);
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
mod contact_velocity_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth_data::{ClothData, ClothParticle, DistanceConstraint};
    use crate::constraint::compute_dihedral_angle;
    use glam::{Quat, Vec3};

    fn make_two_particle_cloth(distance: f32, rest_length: f32) -> ClothData {
        ClothData {
            use_gravity: false,
            solver_frequency: 1,
            stretch_stiffness: 1.0,
            particles: vec![
                ClothParticle::new(Vec3::new(0.0, 0.0, 0.0), 1.0),
                ClothParticle::new(Vec3::new(distance, 0.0, 0.0), 1.0),
            ],
            stretch_constraints: vec![DistanceConstraint {
                p1: 0,
                p2: 1,
                rest_length,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn gravity_drops_particles() {
        let mut cloth = ClothData {
            solver_frequency: 1,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            particles: vec![ClothParticle::new(Vec3::new(0.0, 10.0, 0.0), 1.0)],
            ..Default::default()
        };

        simulate(&mut cloth, 1.0 / 60.0);

        assert!(
            cloth.particles[0].position.y < 10.0,
            "particle should fall, y = {}",
            cloth.particles[0].position.y
        );
    }

    #[test]
    fn pinned_particle_does_not_move() {
        let pinned_pos = Vec3::new(1.0, 2.0, 3.0);
        let mut cloth = ClothData {
            solver_frequency: 10,
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            external_acceleration: Vec3::new(5.0, 0.0, 3.0),
            particles: vec![
                ClothParticle::new(pinned_pos, 0.0), // pinned
                ClothParticle::new(Vec3::new(2.0, 2.0, 3.0), 1.0),
            ],
            stretch_constraints: vec![DistanceConstraint {
                p1: 0,
                p2: 1,
                rest_length: 1.0,
            }],
            ..Default::default()
        };

        for _ in 0..100 {
            simulate(&mut cloth, 1.0 / 60.0);
        }

        assert_eq!(
            cloth.particles[0].position, pinned_pos,
            "pinned particle must not move"
        );
        assert_eq!(cloth.particles[0].velocity, Vec3::ZERO);
    }

    #[test]
    fn distance_constraint_convergence() {
        let mut cloth = make_two_particle_cloth(2.0, 1.0);
        cloth.solver_frequency = 1;
        cloth.stretch_stiffness = 1.0;

        let mut prev_residual = f32::MAX;
        for iteration in 0..20 {
            // Reset positions to test pure constraint projection
            if iteration == 0 {
                // already set
            }
            simulate(&mut cloth, 0.0); // dt=0 to only run constraint solve

            let dist = (cloth.particles[1].position - cloth.particles[0].position).length();
            let residual = (dist - 1.0).abs();

            assert!(
                residual <= prev_residual + 1e-6,
                "residual should decrease: iteration={}, prev={}, curr={}",
                iteration,
                prev_residual,
                residual,
            );
            prev_residual = residual;
        }

        assert!(
            prev_residual < 0.01,
            "residual should be small after 20 iterations: {}",
            prev_residual
        );
    }

    #[test]
    fn zero_solver_frequency_no_panic() {
        let mut cloth = ClothData {
            solver_frequency: 0,
            particles: vec![ClothParticle::new(Vec3::new(0.0, 5.0, 0.0), 1.0)],
            ..Default::default()
        };

        // Should not panic, solver_frequency.max(1) ensures at least 1 substep
        simulate(&mut cloth, 1.0 / 60.0);
    }

    #[test]
    fn bend_angle_difference_wraps_across_signed_pi() {
        let epsilon = 0.001;
        let pi = std::f32::consts::PI;

        let positive_crossing = shortest_signed_angle_difference(-pi + epsilon, pi);
        let negative_crossing = shortest_signed_angle_difference(pi - epsilon, -pi);

        assert!((positive_crossing - epsilon).abs() < 1e-6);
        assert!((negative_crossing + epsilon).abs() < 1e-6);
        assert_eq!(shortest_signed_angle_difference(0.0, pi), pi);
    }

    #[test]
    fn folded_bend_constraint_flattens_toward_rest() {
        let rest_positions = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
        ];
        let pi = std::f32::consts::PI;
        let measured_rest = compute_dihedral_angle(
            rest_positions[1],
            rest_positions[2],
            rest_positions[0],
            rest_positions[3],
        );
        assert!((measured_rest.abs() - pi).abs() < 1e-6);

        let shared_edge = (rest_positions[2] - rest_positions[1]).normalize();
        let folded_position = rest_positions[1]
            + Quat::from_axis_angle(shared_edge, std::f32::consts::FRAC_PI_4)
                * (rest_positions[3] - rest_positions[1]);
        let mut particles = rest_positions
            .iter()
            .enumerate()
            .map(|(index, position)| {
                ClothParticle::new(*position, if index == 3 { 1.0 } else { 0.0 })
            })
            .collect::<Vec<_>>();
        particles[3].position = folded_position;
        particles[3].prev_position = folded_position;

        let mut cloth = ClothData {
            use_gravity: false,
            solver_frequency: 1,
            stretch_stiffness: 0.0,
            bend_stiffness: 0.2,
            particles,
            bend_constraints: vec![BendConstraint {
                p1: 1,
                p2: 2,
                p3: 0,
                p4: 3,
                rest_angle: pi,
            }],
            ..Default::default()
        };

        let current_angle = |particles: &[ClothParticle]| {
            compute_dihedral_angle(
                particles[1].position,
                particles[2].position,
                particles[0].position,
                particles[3].position,
            )
        };
        let initial_angle = current_angle(&cloth.particles);
        let initial_error = (pi - initial_angle.abs()).abs();
        let initial_distance = folded_position.distance(rest_positions[3]);
        assert!(
            initial_angle < 0.0,
            "the folded current angle must cross the -pi branch, got {initial_angle}"
        );

        for _ in 0..60 {
            simulate(&mut cloth, 0.0);
        }

        let final_error = (pi - current_angle(&cloth.particles).abs()).abs();
        assert!(
            final_error < initial_error * 0.1,
            "bend error should shrink from {initial_error}, got {final_error}"
        );
        assert!(
            cloth.particles[3].position.distance(rest_positions[3]) < initial_distance,
            "the folded vertex should move toward its flat rest position"
        );
        for index in 0..3 {
            assert_eq!(cloth.particles[index].position, rest_positions[index]);
        }
    }

    #[test]
    fn degenerate_zero_length_edge_no_panic() {
        // Two particles at the same position
        let mut cloth = ClothData {
            use_gravity: false,
            solver_frequency: 10,
            stretch_stiffness: 1.0,
            particles: vec![
                ClothParticle::new(Vec3::ZERO, 1.0),
                ClothParticle::new(Vec3::ZERO, 1.0),
            ],
            stretch_constraints: vec![DistanceConstraint {
                p1: 0,
                p2: 1,
                rest_length: 0.0,
            }],
            ..Default::default()
        };

        // Should not panic or produce NaN
        simulate(&mut cloth, 1.0 / 60.0);

        assert!(
            !cloth.particles[0].position.x.is_nan(),
            "position should not be NaN"
        );
        assert!(
            !cloth.particles[1].position.x.is_nan(),
            "position should not be NaN"
        );
    }

    #[test]
    fn energy_non_increasing_without_external_forces() {
        // A chain of particles with some initial velocity
        let mut cloth = ClothData {
            use_gravity: false,
            external_acceleration: Vec3::ZERO,
            damping: 0.0,
            solver_frequency: 5,
            stretch_stiffness: 1.0,
            particles: vec![
                ClothParticle {
                    position: Vec3::new(0.0, 0.0, 0.0),
                    prev_position: Vec3::new(0.0, 0.0, 0.0),
                    velocity: Vec3::new(1.0, 0.5, 0.0),
                    inv_mass: 1.0,
                },
                ClothParticle {
                    position: Vec3::new(1.0, 0.0, 0.0),
                    prev_position: Vec3::new(1.0, 0.0, 0.0),
                    velocity: Vec3::new(-0.5, 0.3, 0.0),
                    inv_mass: 1.0,
                },
                ClothParticle {
                    position: Vec3::new(2.0, 0.0, 0.0),
                    prev_position: Vec3::new(2.0, 0.0, 0.0),
                    velocity: Vec3::new(0.0, -0.8, 0.0),
                    inv_mass: 1.0,
                },
            ],
            stretch_constraints: vec![
                DistanceConstraint {
                    p1: 0,
                    p2: 1,
                    rest_length: 1.0,
                },
                DistanceConstraint {
                    p1: 1,
                    p2: 2,
                    rest_length: 1.0,
                },
            ],
            ..Default::default()
        };

        let kinetic_energy = |particles: &[ClothParticle]| -> f32 {
            particles
                .iter()
                .filter(|p| p.inv_mass > 0.0)
                .map(|p| {
                    let mass = 1.0 / p.inv_mass;
                    0.5 * mass * p.velocity.length_squared()
                })
                .sum::<f32>()
        };

        let mut prev_energy = kinetic_energy(&cloth.particles);

        for step in 0..100 {
            simulate(&mut cloth, 1.0 / 60.0);
            let energy = kinetic_energy(&cloth.particles);
            assert!(
                energy <= prev_energy + 1e-3,
                "energy should be non-increasing: step={}, prev={}, curr={}",
                step,
                prev_energy,
                energy
            );
            prev_energy = energy;
        }
    }

    #[test]
    fn sphere_collision_pushout() {
        use crate::cloth_data::SphereColliderDef;

        // Particle above a sphere at origin
        let mut cloth = ClothData {
            use_gravity: true,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            solver_frequency: 10,
            stretch_stiffness: 1.0,
            world_collision_distance: 0.0,
            particles: vec![ClothParticle::new(Vec3::new(0.0, 2.0, 0.0), 1.0)],
            resolved_spheres: vec![SphereColliderDef {
                center: Vec3::ZERO,
                radius: 1.0,
            }],
            ..Default::default()
        };

        // Simulate for a while so particle falls
        for _ in 0..120 {
            simulate(&mut cloth, 1.0 / 60.0);
        }

        let dist = cloth.particles[0].position.distance(Vec3::ZERO);
        assert!(
            dist >= 1.0 - 0.05,
            "particle should be on or outside sphere surface, dist = {}",
            dist
        );
    }
}
