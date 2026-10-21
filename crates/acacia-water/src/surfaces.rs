//! The water surfaces of a world, kept moving for the queries gameplay
//! makes against them.

use acacia_core::Entity;
use acacia_ecs::{Active, FixedTimestep, GlobalTransform3D, Query, Res, ResMut};
use glam::{Vec2, Vec3};

use crate::{SurfaceWaves, WaterSample, WaterSurface};

/// The set the water surfaces advance in, in the fixed update, ahead of
/// anything that queries them.
pub const WATER_SURFACES_SET: &str = "WaterSurfaces";

/// The world's water surfaces, as they stand at the fixed step being run.
///
/// The waves move on the fixed clock, so every machine that runs the same
/// fixed steps samples the same water.
#[derive(Debug, Default)]
pub struct WaterSurfaces {
    placed: Vec<PlacedSurface>,
    time: f64,
}

impl acacia_ecs::Resource for WaterSurfaces {}

#[derive(Debug, Clone)]
struct PlacedSurface {
    entity: Entity,
    authored: WaterSurface,
    origin: Vec3,
    waves: SurfaceWaves,
}

impl PlacedSurface {
    fn offset(&self, position: Vec3) -> Vec2 {
        Vec2::new(position.x - self.origin.x, position.z - self.origin.z)
    }
}

impl WaterSurfaces {
    /// The surface over `position`, world m, or `None` where no water
    /// covers it. Where surfaces overlap, the one nearest the point
    /// vertically answers.
    pub fn sample(&self, position: Vec3) -> Option<WaterSample> {
        self.placed
            .iter()
            .filter(|surface| surface.authored.covers(surface.offset(position)))
            .map(|surface| {
                surface
                    .waves
                    .sample(surface.origin.y, surface.offset(position))
            })
            .min_by(|a, b| {
                (a.height - position.y)
                    .abs()
                    .total_cmp(&(b.height - position.y).abs())
            })
    }

    /// The moment the waves stand at, s on the fixed clock.
    pub fn time(&self) -> f64 {
        self.time
    }

    #[cfg(feature = "runtime-render")]
    pub(crate) fn rendered_surfaces(&self) -> impl Iterator<Item = (Entity, &WaterSurface)> {
        self.placed
            .iter()
            .map(|surface| (surface.entity, &surface.authored))
    }

    /// How many surfaces the world holds.
    pub fn len(&self) -> usize {
        self.placed.len()
    }

    /// Whether the world holds no water.
    pub fn is_empty(&self) -> bool {
        self.placed.is_empty()
    }

    /// Place `surfaces`, each an entity, its authored surface and its world
    /// position, and move their waves to `time` s.
    ///
    /// A surface that still raises the waves it raised before keeps them,
    /// so moving a surface or editing its optics does not draw its sea anew.
    pub fn place<'a>(
        &mut self,
        surfaces: impl IntoIterator<Item = (Entity, &'a WaterSurface, Vec3)>,
        time: f64,
    ) {
        let mut previous = std::mem::take(&mut self.placed);
        for (entity, authored, origin) in surfaces {
            let kept = previous
                .iter()
                .position(|placed| {
                    placed.entity == entity && placed.authored.raises_the_same_waves_as(authored)
                })
                .map(|index| previous.swap_remove(index).waves);
            let mut waves = kept.unwrap_or_else(|| {
                SurfaceWaves::new(
                    &authored.spectrum(),
                    authored.choppiness,
                    u64::from(authored.seed),
                )
            });
            waves.advance_to(time);
            self.placed.push(PlacedSurface {
                entity,
                authored: authored.clone(),
                origin,
                waves,
            });
        }
        self.time = time;
    }
}

/// Move the world's water to the fixed step being run.
///
/// The waves stand at the moment the step starts, the same moment the
/// bodies it moves start from: the first step sees them at time zero.
pub fn update_water_surfaces(
    surfaces: Query<'_, (Entity, &WaterSurface, &GlobalTransform3D), Active>,
    fixed: Option<Res<'_, FixedTimestep>>,
    mut placed: ResMut<'_, WaterSurfaces>,
) {
    let time = fixed.map_or(0.0, |fixed| {
        fixed.tick_count.saturating_sub(1) as f64 * f64::from(fixed.fixed_delta_secs)
    });
    placed.place(
        surfaces
            .iter()
            .map(|(entity, surface, transform)| (entity, surface, transform.position)),
        time,
    );
}

#[cfg(test)]
#[path = "tests/surfaces/mod.rs"]
mod tests;
