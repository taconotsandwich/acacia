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
#[path = "tests/generate/mod.rs"]
mod tests;
