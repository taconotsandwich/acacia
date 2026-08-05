//! Turning an authored mesh into simulable cloth.
//!
//! [`ClothGeometry`] is the whole derivation: mesh vertices become particles and
//! mesh topology becomes the stretch and bend constraints the solver iterates,
//! through the generators in [`crate::constraint`]. It is deliberately free of
//! the asset layer — it takes plain positions and indices — so the tier that
//! owns the `Mesh` asset ([`crate::mesh_source`]) is the only part of the path
//! that needs acacia-mesh, and the derivation itself is exercised without one.
//!
//! Nothing here writes back to the authored document. The geometry is built
//! from a mesh the cloth *references* and applied to the component's runtime
//! fields; the mesh asset is only ever read.

use glam::Vec3;

use crate::cloth_data::{
    BendConstraint, ClothData, ClothParticle, ClothSkinningCoefficient, DistanceConstraint,
};
use crate::constraint::{generate_bend_constraints, generate_stretch_constraints};

/// Inverse mass for the vertex at `index`, i.e. whether it is pinned.
///
/// A vertex with no coefficient is free. A coefficient's `max_distance` is how
/// far the vertex may travel from where it was generated, so `0` (and anything
/// below) pins it; the solver reads inverse mass `0` as immovable. `NaN` fails
/// the comparison and leaves the vertex free, which is the safe direction: a
/// bad value must not silently freeze a whole cloth.
pub fn vertex_inv_mass(coefficients: &[ClothSkinningCoefficient], index: usize) -> f32 {
    match coefficients.get(index) {
        Some(coefficient) if coefficient.max_distance <= 0.0 => 0.0,
        _ => 1.0,
    }
}

/// Re-derive every particle's pinned state from the current coefficients.
///
/// Called after the coefficient array is replaced so a pin takes effect without
/// regenerating geometry. Pinning also clears the particle's velocity: the
/// solver stops integrating a pinned particle, and a stale velocity would
/// reappear the moment it was unpinned.
pub fn apply_pinning(cloth: &mut ClothData) {
    for (index, particle) in cloth.particles.iter_mut().enumerate() {
        particle.inv_mass = vertex_inv_mass(&cloth.coefficients, index);
        if particle.inv_mass == 0.0 {
            particle.velocity = Vec3::ZERO;
            particle.prev_position = particle.position;
        }
    }
}

/// Particles and constraints derived from one mesh, ready to be applied to any
/// number of cloths that reference it.
#[derive(Clone, Debug, Default)]
pub struct ClothGeometry {
    positions: Vec<Vec3>,
    stretch: Vec<DistanceConstraint>,
    bend: Vec<BendConstraint>,
}

impl ClothGeometry {
    /// Build the geometry for a triangle mesh.
    ///
    /// Returns `None` for anything the solver could not use: no vertices, fewer
    /// than three indices, or an index past the end of the vertex list. The
    /// out-of-range check is load-bearing — the constraint generators index
    /// positions directly, so a malformed mesh would panic inside them.
    pub fn from_topology(positions: &[[f32; 3]], indices: &[u32]) -> Option<Self> {
        if positions.is_empty() || indices.len() < 3 {
            return None;
        }
        if indices
            .iter()
            .any(|index| *index as usize >= positions.len())
        {
            return None;
        }

        let positions = positions
            .iter()
            .map(|position| Vec3::from_array(*position))
            .collect::<Vec<_>>();
        let stretch = generate_stretch_constraints(indices, &positions);
        let bend = generate_bend_constraints(indices, &positions);
        Some(Self {
            positions,
            stretch,
            bend,
        })
    }

    /// Rest positions, one per particle.
    pub fn positions(&self) -> &[Vec3] {
        &self.positions
    }

    /// Stretch constraints, one per unique mesh edge.
    pub fn stretch_constraints(&self) -> &[DistanceConstraint] {
        &self.stretch
    }

    /// Bend constraints, one per interior edge shared by exactly two triangles.
    pub fn bend_constraints(&self) -> &[BendConstraint] {
        &self.bend
    }

    /// Replace a cloth's particles and constraints with this geometry.
    ///
    /// Particles start at rest at the mesh's own vertex positions (mesh-local,
    /// which is the space [`crate::mesh_output`] hands back to the renderer) and
    /// are pinned per the cloth's coefficients.
    pub fn apply_to(&self, cloth: &mut ClothData) {
        cloth.particles.clear();
        cloth.particles.reserve(self.positions.len());
        for (index, position) in self.positions.iter().enumerate() {
            cloth.particles.push(ClothParticle::new(
                *position,
                vertex_inv_mass(&cloth.coefficients, index),
            ));
        }
        cloth.stretch_constraints = self.stretch.clone();
        cloth.bend_constraints = self.bend.clone();
    }
}

/// Drop geometry previously generated for a cloth whose mesh reference is gone.
pub fn clear_generated_geometry(cloth: &mut ClothData) {
    cloth.particles.clear();
    cloth.stretch_constraints.clear();
    cloth.bend_constraints.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit quad: two triangles sharing the 1-2 diagonal. Four vertices, five
    /// unique edges, one interior edge.
    fn quad() -> (Vec<[f32; 3]>, Vec<u32>) {
        (
            vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
            ],
            vec![0, 1, 2, 1, 3, 2],
        )
    }

    fn grid_5x5() -> (Vec<[f32; 3]>, Vec<u32>) {
        let mut positions = Vec::with_capacity(25);
        for row in 0..5 {
            for column in 0..5 {
                positions.push([column as f32, -(row as f32), 0.0]);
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

        (positions, indices)
    }

    #[test]
    fn quad_topology_yields_the_expected_counts() {
        let (positions, indices) = quad();
        let geometry = ClothGeometry::from_topology(&positions, &indices)
            .expect("a two-triangle quad is usable geometry");

        assert_eq!(geometry.positions().len(), 4);
        assert_eq!(geometry.stretch_constraints().len(), 5);
        assert_eq!(geometry.bend_constraints().len(), 1);
        assert_eq!(geometry.positions()[3], Vec3::new(1.0, -1.0, 0.0));
    }

    #[test]
    fn applying_geometry_fills_a_cloth_the_solver_can_iterate() {
        let (positions, indices) = quad();
        let geometry = ClothGeometry::from_topology(&positions, &indices).unwrap();

        let mut cloth = ClothData::default();
        geometry.apply_to(&mut cloth);

        assert_eq!(cloth.particles.len(), 4);
        assert_eq!(cloth.stretch_constraints.len(), 5);
        assert_eq!(cloth.bend_constraints.len(), 1);
        for particle in &cloth.particles {
            assert_eq!(particle.inv_mass, 1.0);
            assert_eq!(particle.velocity, Vec3::ZERO);
            assert_eq!(particle.prev_position, particle.position);
        }
    }

    #[test]
    fn degenerate_topology_yields_no_geometry() {
        assert!(ClothGeometry::from_topology(&[], &[]).is_none());
        assert!(ClothGeometry::from_topology(&[[0.0, 0.0, 0.0]], &[]).is_none());
        // An index past the end of the vertex list would panic inside the
        // constraint generators.
        assert!(ClothGeometry::from_topology(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            &[0, 1, 7],
        )
        .is_none());
    }

    #[test]
    fn zero_max_distance_pins_and_a_positive_one_frees() {
        let (positions, indices) = quad();
        let geometry = ClothGeometry::from_topology(&positions, &indices).unwrap();

        let mut cloth = ClothData {
            coefficients: vec![
                ClothSkinningCoefficient::default(),
                ClothSkinningCoefficient::default(),
                ClothSkinningCoefficient {
                    max_distance: 1.0,
                    collision_sphere_distance: 0.0,
                },
            ],
            ..Default::default()
        };
        geometry.apply_to(&mut cloth);

        let masses = cloth
            .particles
            .iter()
            .map(|particle| particle.inv_mass)
            .collect::<Vec<_>>();
        // Vertices 0 and 1 are pinned by max_distance 0; vertex 2 is freed by a
        // positive one; vertex 3 has no coefficient at all and stays free.
        assert_eq!(masses, vec![0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn flat_grid_at_rest_stays_at_rest_with_bending() {
        let (positions, indices) = grid_5x5();
        let geometry = ClothGeometry::from_topology(&positions, &indices).unwrap();
        let pi = std::f32::consts::PI;
        let positive_pi = geometry
            .bend_constraints()
            .iter()
            .filter(|constraint| (constraint.rest_angle - pi).abs() < 1e-6)
            .count();
        let negative_pi = geometry
            .bend_constraints()
            .iter()
            .filter(|constraint| (constraint.rest_angle + pi).abs() < 1e-6)
            .count();

        assert_eq!(geometry.bend_constraints().len(), 40);
        assert!(positive_pi > 0, "the grid must contain +pi rest angles");
        assert!(negative_pi > 0, "the grid must contain -pi rest angles");
        assert_eq!(positive_pi + negative_pi, 40);

        let mut cloth = ClothData {
            use_gravity: false,
            bend_stiffness: 0.2,
            ..Default::default()
        };
        geometry.apply_to(&mut cloth);

        for _ in 0..60 {
            crate::solver::simulate(&mut cloth, 1.0 / 60.0);
        }

        for (index, (particle, rest_position)) in
            cloth.particles.iter().zip(geometry.positions()).enumerate()
        {
            let drift = particle.position.distance(*rest_position);
            assert!(
                drift < 1e-4,
                "particle {index} drifted {drift} from its rest position"
            );
        }
    }

    #[test]
    fn pinning_the_top_edge_holds_the_cloth_up() {
        let (positions, indices) = quad();
        let geometry = ClothGeometry::from_topology(&positions, &indices).unwrap();

        let hanging_cloth = |coefficients: Vec<ClothSkinningCoefficient>| {
            let mut cloth = ClothData {
                solver_frequency: 4,
                use_gravity: true,
                gravity: Vec3::new(0.0, -9.81, 0.0),
                bend_stiffness: 0.2,
                coefficients,
                ..Default::default()
            };
            geometry.apply_to(&mut cloth);
            for _ in 0..60 {
                crate::solver::simulate(&mut cloth, 1.0 / 60.0);
            }
            cloth
        };

        // Vertices 0 and 1 are the top edge; pinning them must leave them
        // exactly where they were generated after a second of gravity.
        let pinned = hanging_cloth(vec![
            ClothSkinningCoefficient::default(),
            ClothSkinningCoefficient::default(),
        ]);
        assert_eq!(pinned.particles[0].position, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(pinned.particles[1].position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(pinned.particles[0].velocity, Vec3::ZERO);
        // The unpinned bottom edge hangs from them at roughly the rest length
        // rather than falling away.
        assert!(
            pinned.particles[2].position.y > -1.1 && pinned.particles[2].position.y < -0.9,
            "the bottom edge must hang from the pins, y = {}",
            pinned.particles[2].position.y
        );
        assert!(pinned.particles[3].position.y > -1.1 && pinned.particles[3].position.y < -0.9);

        // Same cloth with nothing pinned: the whole thing falls off the world,
        // which is what the pins are there to prevent.
        let loose = hanging_cloth(Vec::new());
        assert!(
            loose.particles[2].position.y < -3.0,
            "an unpinned cloth must fall freely, y = {}",
            loose.particles[2].position.y
        );
        assert!(loose.particles[0].position.y < -3.0);
    }

    #[test]
    fn applying_pinning_freezes_an_already_moving_particle() {
        let (positions, indices) = quad();
        let geometry = ClothGeometry::from_topology(&positions, &indices).unwrap();

        let mut cloth = ClothData {
            solver_frequency: 4,
            use_gravity: true,
            ..Default::default()
        };
        geometry.apply_to(&mut cloth);
        for _ in 0..10 {
            crate::solver::simulate(&mut cloth, 1.0 / 60.0);
        }
        assert!(cloth.particles[0].velocity.y < 0.0);

        cloth.coefficients = vec![ClothSkinningCoefficient::default()];
        apply_pinning(&mut cloth);

        let held = cloth.particles[0].position;
        assert_eq!(cloth.particles[0].inv_mass, 0.0);
        assert_eq!(cloth.particles[0].velocity, Vec3::ZERO);
        for _ in 0..10 {
            crate::solver::simulate(&mut cloth, 1.0 / 60.0);
        }
        assert_eq!(cloth.particles[0].position, held);
        assert_eq!(cloth.particles[1].inv_mass, 1.0);
    }

    #[test]
    fn clearing_generated_geometry_empties_the_solver_inputs() {
        let (positions, indices) = quad();
        let geometry = ClothGeometry::from_topology(&positions, &indices).unwrap();
        let mut cloth = ClothData::default();
        geometry.apply_to(&mut cloth);

        clear_generated_geometry(&mut cloth);

        assert!(cloth.particles.is_empty());
        assert!(cloth.stretch_constraints.is_empty());
        assert!(cloth.bend_constraints.is_empty());
    }
}
