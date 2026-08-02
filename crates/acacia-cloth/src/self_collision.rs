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
mod tests {
    use super::*;
    use crate::cloth_data::{ClothData, ClothParticle, DistanceConstraint};
    use crate::solver::simulate;
    use glam::Vec3;

    fn free_pair(a: Vec3, b: Vec3) -> Vec<ClothParticle> {
        vec![ClothParticle::new(a, 1.0), ClothParticle::new(b, 1.0)]
    }

    #[test]
    fn a_close_pair_is_pushed_out_to_the_distance() {
        let mut particles = free_pair(Vec3::ZERO, Vec3::new(0.4, 0.0, 0.0));

        solve_self_collisions(&mut particles, 1.0);

        let separation = particles[0].position.distance(particles[1].position);
        assert!(
            (separation - 1.0).abs() < 1e-5,
            "the pair should sit at the distance, got {separation}"
        );
        // Symmetric masses split the correction evenly around the midpoint.
        assert!((particles[0].position.x - -0.3).abs() < 1e-5);
        assert!((particles[1].position.x - 0.7).abs() < 1e-5);
    }

    #[test]
    fn a_pair_already_apart_is_left_alone() {
        let a = Vec3::ZERO;
        let b = Vec3::new(1.5, 0.0, 0.0);
        let mut particles = free_pair(a, b);

        solve_self_collisions(&mut particles, 1.0);

        assert_eq!(particles[0].position, a);
        assert_eq!(particles[1].position, b);
    }

    #[test]
    fn a_disabled_distance_costs_the_pass_nothing() {
        let a = Vec3::ZERO;
        let b = Vec3::new(0.01, 0.0, 0.0);
        for distance in [0.0, -1.0, f32::NAN] {
            let mut particles = free_pair(a, b);

            solve_self_collisions(&mut particles, distance);

            assert_eq!(particles[0].position, a, "distance {distance} must be off");
            assert_eq!(particles[1].position, b, "distance {distance} must be off");
        }
    }

    #[test]
    fn a_pair_straddling_a_cell_boundary_is_still_found() {
        // Cells are one distance wide, so these two sit in neighbouring cells:
        // finding them is the whole reason the neighbourhood is 27 cells and
        // not one.
        let mut particles = free_pair(Vec3::new(0.9, 0.0, 0.0), Vec3::new(1.2, -0.05, 0.05));

        solve_self_collisions(&mut particles, 1.0);

        let separation = particles[0].position.distance(particles[1].position);
        assert!(
            (separation - 1.0).abs() < 1e-5,
            "a pair across a cell boundary must still separate, got {separation}"
        );
    }

    #[test]
    fn a_pinned_partner_takes_none_of_the_correction() {
        let pinned = Vec3::ZERO;
        let mut particles = vec![
            ClothParticle::new(pinned, 0.0),
            ClothParticle::new(Vec3::new(0.4, 0.0, 0.0), 1.0),
        ];

        solve_self_collisions(&mut particles, 1.0);

        assert_eq!(particles[0].position, pinned);
        assert!((particles[1].position.x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn two_pinned_particles_do_not_move_each_other() {
        let a = Vec3::ZERO;
        let b = Vec3::new(0.1, 0.0, 0.0);
        let mut particles = vec![ClothParticle::new(a, 0.0), ClothParticle::new(b, 0.0)];

        solve_self_collisions(&mut particles, 1.0);

        assert_eq!(particles[0].position, a);
        assert_eq!(particles[1].position, b);
    }

    #[test]
    fn coincident_particles_have_no_direction_to_separate_along() {
        let mut particles = free_pair(Vec3::ZERO, Vec3::ZERO);

        solve_self_collisions(&mut particles, 1.0);

        assert!(!particles[0].position.x.is_nan());
        assert_eq!(particles[0].position, Vec3::ZERO);
        assert_eq!(particles[1].position, Vec3::ZERO);
    }

    /// Two four-particle patches driven into each other. Each patch is a unit
    /// square, so the authored separation stays below the shortest edge.
    fn two_patches(self_collision_distance: f32) -> ClothData {
        let patch = |y: f32, velocity: Vec3| {
            [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                .into_iter()
                .map(move |(x, z)| ClothParticle {
                    position: Vec3::new(x, y, z),
                    prev_position: Vec3::new(x, y, z),
                    velocity,
                    inv_mass: 1.0,
                })
        };
        let edges = |base: usize| {
            [(0, 1), (0, 2), (1, 3), (2, 3)]
                .into_iter()
                .map(move |(a, b)| DistanceConstraint {
                    p1: base + a,
                    p2: base + b,
                    rest_length: 1.0,
                })
        };

        let mut cloth = ClothData {
            solver_frequency: 10,
            use_gravity: false,
            self_collision_distance,
            particles: patch(0.4, Vec3::new(0.0, -1.0, 0.0))
                .chain(patch(-0.4, Vec3::new(0.0, 1.0, 0.0)))
                .collect(),
            stretch_constraints: edges(0).chain(edges(4)).collect(),
            ..Default::default()
        };
        for _ in 0..60 {
            simulate(&mut cloth, 1.0 / 60.0);
        }
        cloth
    }

    fn closest_approach(cloth: &ClothData) -> f32 {
        let mut closest = f32::MAX;
        for upper in &cloth.particles[..4] {
            for lower in &cloth.particles[4..] {
                closest = closest.min(upper.position.distance(lower.position));
            }
        }
        closest
    }

    #[test]
    fn self_collision_holds_two_approaching_regions_apart() {
        let cloth = two_patches(0.5);
        let closest = closest_approach(&cloth);

        assert!(
            closest >= 0.5 - 1e-3,
            "the patches must hold the authored separation, closest = {closest}"
        );
        assert!(
            cloth.particles[0].position.y > cloth.particles[4].position.y,
            "the patches must not swap sides"
        );
    }

    #[test]
    fn a_cloth_without_a_self_collision_distance_passes_through_itself() {
        // Zero (the default), a negative value and NaN all leave the pass off,
        // and the patches drive straight through each other as they always did.
        for distance in [0.0, -1.0, f32::NAN] {
            let cloth = two_patches(distance);
            assert!(
                cloth.particles[0].position.y < cloth.particles[4].position.y,
                "self collision distance {distance} must leave the pass off, \
                 upper y = {}, lower y = {}",
                cloth.particles[0].position.y,
                cloth.particles[4].position.y
            );
        }
    }
}
