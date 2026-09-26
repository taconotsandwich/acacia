use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_physics2d::Rigidbody2D;
use acacia_render2d::PixelsPerUnit;

use crate::tilemap::Tilemap2D;

use super::generation::regenerate_one;
use acacia_ecs::Active;

/// Default pixels-per-unit used when no `PixelsPerUnit` resource is present.
/// Mirrors `acacia_render2d::DEFAULT_PIXELS_PER_UNIT` so headless tests behave
/// the same as the full plugin stack.
const DEFAULT_PPU: f32 = 100.0;

/// `PreRender` exclusive system. Walks every entity carrying both
/// [`Tilemap2D`] and [`Rigidbody2D`], regenerates the child collider set when
/// the tilemap revision or collider dependencies have changed since the last
/// run.
///
/// Tilemaps without a `Rigidbody2D` are skipped (opt-in contract). Tilemaps
/// whose tile grid hasn't been hydrated (`Tilemap2D::is_empty()`) or whose
/// `Tileset` asset isn't loaded yet are also skipped — both unblock once
/// hydration finishes and the asset finishes loading.
pub fn generate_tilemap_colliders_system(world: &mut World) {
    let tilemap_tid = ComponentTypeId::of::<Tilemap2D>();
    let body_tid = ComponentTypeId::of::<Rigidbody2D>();

    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .map(|p| p.0)
        .unwrap_or(DEFAULT_PPU);

    let mut candidates: Vec<Entity> = Vec::new();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(tilemap_tid) || !table.has_component(body_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<Tilemap2D>(entity)
                || !world.is_component_enabled::<Rigidbody2D>(entity)
            {
                continue;
            }
            candidates.push(entity);
        }
    }

    for entity in candidates {
        regenerate_one(world, entity, ppu);
    }
}
