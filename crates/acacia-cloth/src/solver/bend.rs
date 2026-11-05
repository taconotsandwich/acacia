use glam::Vec3;

use super::shortest_signed_angle_difference;
use crate::cloth_data::{BendConstraint, ClothParticle};
use crate::constraint::{DihedralMeasurement, measure_dihedral};

pub(super) fn dihedral_angle_gradients(
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    p4: Vec3,
    dihedral: &DihedralMeasurement,
) -> Option<[Vec3; 4]> {
    let edge = p2 - p1;
    let edge_len_squared = edge.length_squared();
    if !edge_len_squared.is_finite() || edge_len_squared < 1e-14 {
        return None;
    }

    let normal1 = (p3 - p1).cross(edge);
    let normal2 = (p4 - p1).cross(edge);
    let normal1_len_squared = normal1.length_squared();
    let normal2_len_squared = normal2.length_squared();
    if !normal1_len_squared.is_finite()
        || !normal2_len_squared.is_finite()
        || normal1_len_squared < 1e-14
        || normal2_len_squared < 1e-14
    {
        return None;
    }

    let edge_len = edge_len_squared.sqrt();
    let grad3 = dihedral.normal1 * (edge_len / normal1_len_squared.sqrt());
    let grad4 = dihedral.normal2 * (-edge_len / normal2_len_squared.sqrt());
    let edge_fraction3 = (p3 - p1).dot(edge) / edge_len_squared;
    let edge_fraction4 = (p4 - p1).dot(edge) / edge_len_squared;
    let grad2 = -grad3 * edge_fraction3 - grad4 * edge_fraction4;
    let grad1 = -grad2 - grad3 - grad4;

    Some([grad1, grad2, grad3, grad4])
}

/// Solve bend constraints by projecting the signed dihedral angle error.
pub(super) fn solve_bend_constraints(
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
        let Some(gradients) = dihedral_angle_gradients(e1, e2, p3, p4, &dihedral) else {
            continue;
        };

        let angle_diff = shortest_signed_angle_difference(dihedral.angle, c.rest_angle);
        if angle_diff.abs() < 1e-6 {
            continue;
        }

        let particle_indices = [c.p1, c.p2, c.p3, c.p4];
        let inverse_masses = particle_indices.map(|index| particles[index].inv_mass);
        let denominator = inverse_masses
            .iter()
            .zip(&gradients)
            .map(|(inverse_mass, gradient)| inverse_mass * gradient.length_squared())
            .sum::<f32>();
        if !denominator.is_finite() || denominator <= 0.0 {
            continue;
        }

        let scale = -(angle_diff * stiffness / denominator);
        for ((particle_index, inverse_mass), gradient) in particle_indices
            .into_iter()
            .zip(inverse_masses)
            .zip(gradients)
        {
            particles[particle_index].position += gradient * (scale * inverse_mass);
        }
    }
}
