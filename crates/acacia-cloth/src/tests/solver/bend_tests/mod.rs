use glam::Vec3;

use super::bend::dihedral_angle_gradients;
use super::{shortest_signed_angle_difference, simulate};
use crate::cloth_data::ClothData;
use crate::constraint::measure_dihedral;
use crate::generate::ClothGeometry;

const FIXED_DT: f32 = 1.0 / 60.0;
const SPEED_LIMIT: f32 = 0.5;
const DISPLACEMENT_LIMIT: f32 = 0.05;

#[derive(Clone, Copy)]
struct PerturbationMetrics {
    peak_speed: f32,
    max_abs_z: f32,
}

fn measured_angle(positions: &[Vec3; 4]) -> f32 {
    measure_dihedral(positions[0], positions[1], positions[2], positions[3])
        .expect("the test hinge is non-degenerate")
        .angle
}

fn assert_gradients_match(name: &str, positions: [Vec3; 4]) {
    let measurement = measure_dihedral(positions[0], positions[1], positions[2], positions[3])
        .expect("the test hinge is non-degenerate");
    let analytic = dihedral_angle_gradients(
        positions[0],
        positions[1],
        positions[2],
        positions[3],
        &measurement,
    )
    .expect("the test hinge has gradients");
    let epsilon = 1e-3;

    for vertex in 0..4 {
        for axis in 0..3 {
            let mut positive = positions;
            let mut negative = positions;
            positive[vertex][axis] += epsilon;
            negative[vertex][axis] -= epsilon;
            let finite_difference = shortest_signed_angle_difference(
                measured_angle(&positive),
                measured_angle(&negative),
            ) / (2.0 * epsilon);
            let expected = analytic[vertex][axis];
            let tolerance = 1e-3 + 1e-2 * expected.abs().max(finite_difference.abs());
            assert!(
                (expected - finite_difference).abs() <= tolerance,
                "{name} vertex {vertex} axis {axis}: analytic {expected}, finite difference {finite_difference}, tolerance {tolerance}"
            );
        }
    }

    let gradient_sum = analytic
        .into_iter()
        .fold(Vec3::ZERO, |sum, gradient| sum + gradient);
    assert!(
        gradient_sum.length() < 1e-5,
        "{name} gradients must be translation invariant, sum = {gradient_sum}"
    );
}

#[test]
fn signed_dihedral_gradients_match_finite_differences() {
    let generic = [
        Vec3::new(-0.2, 0.1, 0.3),
        Vec3::new(1.3, -0.1, 0.2),
        Vec3::new(0.1, 1.0, -0.4),
        Vec3::new(0.8, -0.6, 0.9),
    ];
    let swapped_opposites = [generic[0], generic[1], generic[3], generic[2]];
    let reversed_edge = [generic[1], generic[0], generic[2], generic[3]];
    let near_positive_pi = [
        Vec3::ZERO,
        Vec3::X,
        Vec3::new(0.2, 1.0, 0.0),
        Vec3::new(0.8, -1.0, 0.001),
    ];
    let near_negative_pi = [
        Vec3::ZERO,
        Vec3::X,
        Vec3::new(0.2, 1.0, 0.0),
        Vec3::new(0.8, -1.0, -0.001),
    ];

    for (name, positions) in [
        ("generic", generic),
        ("swapped opposites", swapped_opposites),
        ("reversed edge", reversed_edge),
        ("near positive pi", near_positive_pi),
        ("near negative pi", near_negative_pi),
    ] {
        assert_gradients_match(name, positions);
    }
}

fn grid_geometry() -> ClothGeometry {
    let mut positions = Vec::with_capacity(25);
    for row in 0..5 {
        for column in 0..5 {
            positions.push([column as f32 * 0.5, -(row as f32) * 0.5, 0.0]);
        }
    }

    let mut indices = Vec::with_capacity(96);
    for row in 0..4 {
        for column in 0..4 {
            let top_left = (row * 5 + column) as u32;
            let top_right = top_left + 1;
            let bottom_left = top_left + 5;
            let bottom_right = bottom_left + 1;
            indices.extend_from_slice(&[
                top_left,
                top_right,
                bottom_left,
                top_right,
                bottom_right,
                bottom_left,
            ]);
        }
    }

    ClothGeometry::from_topology(&positions, &indices).expect("the grid topology is valid")
}

fn perturbation_metrics(solver_frequency: u32) -> PerturbationMetrics {
    let mut cloth = ClothData {
        solver_frequency,
        stretch_stiffness: 1.0,
        bend_stiffness: 0.2,
        damping: 0.1,
        use_gravity: false,
        ..Default::default()
    };
    grid_geometry().apply_to(&mut cloth);

    cloth.particles[12].position.z += 0.01;
    cloth.particles[12].prev_position = cloth.particles[12].position;

    let mut metrics = PerturbationMetrics {
        peak_speed: 0.0,
        max_abs_z: 0.01,
    };
    for _ in 0..120 {
        simulate(&mut cloth, FIXED_DT);
        for particle in &cloth.particles {
            metrics.peak_speed = metrics.peak_speed.max(particle.velocity.length());
            metrics.max_abs_z = metrics.max_abs_z.max(particle.position.z.abs());
        }
    }

    metrics
}

fn assert_perturbation_stays_bounded(solver_frequency: u32) {
    let metrics = perturbation_metrics(solver_frequency);
    eprintln!(
        "bend perturbation frequency {solver_frequency}: peak speed {}, max |z| {}",
        metrics.peak_speed, metrics.max_abs_z
    );
    assert!(
        metrics.peak_speed < SPEED_LIMIT,
        "frequency {solver_frequency} peak speed must stay below {SPEED_LIMIT}, got {}",
        metrics.peak_speed
    );
    assert!(
        metrics.max_abs_z < DISPLACEMENT_LIMIT,
        "frequency {solver_frequency} max |z| must stay below {DISPLACEMENT_LIMIT}, got {}",
        metrics.max_abs_z
    );
}

#[test]
fn perturbed_sheet_stays_stable_with_bending() {
    assert_perturbation_stays_bounded(4);
}

#[test]
fn perturbed_sheet_stays_stable_across_solver_frequencies() {
    for solver_frequency in [1, 8] {
        assert_perturbation_stays_bounded(solver_frequency);
    }
}
