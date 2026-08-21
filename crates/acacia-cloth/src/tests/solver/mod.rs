use super::*;
use crate::cloth_data::{BendConstraint, ClothData, ClothParticle, DistanceConstraint};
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
        .map(|(index, position)| ClothParticle::new(*position, if index == 3 { 1.0 } else { 0.0 }))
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
    for (particle, rest) in cloth.particles.iter().zip(&rest_positions).take(3) {
        assert_eq!(particle.position, *rest);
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
