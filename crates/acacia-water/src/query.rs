use acacia_ecs::World;
use glam::Vec3;

use crate::{WaterSample, WaterSurfaces};

/// Queries of the water left by the world's last fixed step.
pub struct Water;

impl Water {
    pub fn try_sample(world: &World, position: Vec3) -> Option<WaterSample> {
        world
            .get_resource::<WaterSurfaces>()
            .and_then(|surfaces| surfaces.sample(position))
    }

    pub fn sample_many(world: &World, positions: &[Vec3]) -> Vec<Option<WaterSample>> {
        positions
            .iter()
            .map(|&position| Self::try_sample(world, position))
            .collect()
    }
}

#[cfg(test)]
#[path = "tests/query/mod.rs"]
mod tests;
