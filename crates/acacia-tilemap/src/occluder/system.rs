use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ecs::{IncludeInactive, With};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};

use crate::tilemap::Tilemap2D;

use super::TilemapOccluderState;
use super::generation::regenerate_one;

/// `PreRender` exclusive system that syncs [`acacia_light2d::ShadowCaster`]
/// child entities for every [`Tilemap2D`] whose loaded tileset defines tile
/// occluders, and despawns generated children when a tilemap is cleared,
/// disabled, deactivated, or removed.
pub fn generate_tilemap_2d_occluders_system(world: &mut World) {
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map_or(DEFAULT_PIXELS_PER_UNIT, |ppu| ppu.value());

    let mut candidates = Vec::new();
    world.query_each::<Entity, IncludeInactive, With<Tilemap2D>>(|(_, entity)| {
        candidates.push(entity);
    });
    world.query_each::<Entity, IncludeInactive, With<TilemapOccluderState>>(|(_, entity)| {
        candidates.push(entity);
    });
    candidates.sort_unstable();
    candidates.dedup();

    for entity in candidates {
        regenerate_one(world, entity, ppu);
    }
}
