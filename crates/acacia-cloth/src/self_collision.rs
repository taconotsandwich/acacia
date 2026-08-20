//! Contact between a cloth's own particles.
//!
//! Cloth folds through itself unless something keeps its particles apart, and
//! nothing can keep them apart without first knowing which of them are near
//! which. That question is the whole of this module: a uniform grid keyed at
//! the authored distance, which is the cheapest structure that answers it for a
//! few thousand particles spread evenly over a surface. A cloth that never
//! authored a distance never builds one.

use glam::Vec3;
use hashbrown::HashMap;

use crate::cloth_data::ClothParticle;

/// Push every pair of particles closer than `distance` back out to it.
///
/// One Gauss-Seidel pass, like the constraint solves it follows: the substeps
/// are what converge it.
///
/// Disabled unless `distance` is positive. Zero (the default), a negative value
/// and `NaN` all leave the pass without reading a particle or allocating
/// anything, so a cloth that never authored a distance pays nothing for the
/// pass existing.
///
/// The authored distance belongs below the mesh's shortest edge. A wider one
/// puts this pass and the stretch constraints in permanent disagreement, which
/// is why no pair is skipped here for being joined by an edge: at a sane
/// distance there is no pair to skip, and at an insane one the cloth was
/// already fighting itself.
pub fn solve_self_collisions(particles: &mut [ClothParticle], distance: f32) {
    if distance.is_nan() || distance <= 0.0 || particles.len() < 2 {
        return;
    }

    let grid = UniformGrid::build(particles, distance);
    for i in 0..particles.len() {
        let cell = grid.cell_of_particle[i];
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let neighbour = [
                        cell[0].saturating_add(dx),
                        cell[1].saturating_add(dy),
                        cell[2].saturating_add(dz),
                    ];
                    let Some(bucket) = grid.cells.get(&neighbour) else {
                        continue;
                    };
                    // Only the lower index of a pair does the work, so each
                    // pair is resolved once however many cells it spans.
                    for j in bucket.iter().copied().filter(|j| *j > i) {
                        separate(particles, i, j, distance);
                    }
                }
            }
        }
    }
}

/// A uniform grid keyed at the self-collision distance.
///
/// Cells are exactly one distance wide, so a pair closer than the distance is
/// always in the same cell or in two that touch: the 27 cells around a particle
/// are its entire candidate list.
struct UniformGrid {
    cells: HashMap<[i32; 3], Vec<usize>>,
    /// The cell each particle was hashed into. Particles move while the pass
    /// runs, and re-deriving a cell from a moved position would walk a
    /// neighbourhood the grid was not built for.
    cell_of_particle: Vec<[i32; 3]>,
}

impl UniformGrid {
    fn build(particles: &[ClothParticle], cell_size: f32) -> Self {
        let mut cells: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
        let mut cell_of_particle = Vec::with_capacity(particles.len());
        for (index, particle) in particles.iter().enumerate() {
            let cell = cell_for(particle.position, cell_size);
            cells.entry(cell).or_default().push(index);
            cell_of_particle.push(cell);
        }
        Self {
            cells,
            cell_of_particle,
        }
    }
}

fn cell_for(position: Vec3, cell_size: f32) -> [i32; 3] {
    let scaled = position / cell_size;
    // A float-to-int cast saturates rather than wrapping, so a particle flung
    // to the far edge of the world lands in a far cell instead of aliasing onto
    // a near one. `NaN` casts to 0 and is thrown out by the distance test.
    [
        scaled.x.floor() as i32,
        scaled.y.floor() as i32,
        scaled.z.floor() as i32,
    ]
}

/// Move one pair apart to exactly `distance`, split by inverse mass.
///
/// The same projection the stretch constraints use, one-sided: a pair already
/// at or beyond the distance is left alone.
fn separate(particles: &mut [ClothParticle], i: usize, j: usize, distance: f32) {
    let delta = particles[j].position - particles[i].position;
    let dist = delta.length();
    // A `NaN` separation comes from a particle that is already lost; pushing
    // against it would spread the `NaN` to a healthy neighbour.
    if dist.is_nan() || dist >= distance || dist < 1e-7 {
        return;
    }

    let wi = particles[i].inv_mass;
    let wj = particles[j].inv_mass;
    let w = wi + wj;
    if w < 1e-7 {
        return;
    }

    let correction = delta * (1.0 - distance / dist);
    particles[i].position += correction * (wi / w);
    particles[j].position -= correction * (wj / w);
}

#[cfg(test)]
#[path = "tests/self_collision/mod.rs"]
mod tests;
