//! Picking the World View's tilemaps in its 2D layer, and the 2D surface
//! they draw on.

use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Active, IncludeInactive, World, WorldTransform2D};
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewPickOrder, keep_world_view_hit,
    resolve_world_view_asset,
};
use acacia_render2d::PixelsPerUnit;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::{Tilemap2D, encode_tilemap_sort_key};
use glam::Vec2;

use super::geometry::tilemap_world_hit;

/// The topmost tilemap at `world_pt` of the z = 0 plane, by the sort key the
/// 2D pass draws it in. Picking has no frame's atlas table, so it encodes
/// atlas index 0.
fn pick_tilemaps(context: &WorldViewContext<'_>, world_pt: Vec2) -> Option<(WorldViewPickOrder, Entity)> {
    let mut best = None;
    let ppu = context
        .world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    context.world.for_each_instance::<Tilemap2D>(Active, |entity, tilemap| {
        if !context.entity_to_node.contains_key(&entity) {
            return;
        }
        let Some(transform) = context.world.get_component::<WorldTransform2D>(entity) else {
            return;
        };
        let Some(tileset) = resolve_world_view_asset(context.world, tilemap.tileset_handle()) else {
            return;
        };
        // Tilemaps honour only their transform position (rotation/scale
        // are out of scope). Hit-testing is
        // cell-precise: only an occupied tile cell counts, so a
        // higher-layer map's empty cells fall through to whatever
        // renders beneath them.
        if tilemap_world_hit(
            world_pt,
            transform.position().to_glam(),
            tilemap,
            &tileset,
            ppu.0.abs().max(f32::EPSILON),
        ) {
            let sort_key = acacia_render2d::engine::contributed_sort_key(
                context.world,
                entity,
                encode_tilemap_sort_key(tilemap.sort_layer(), tilemap.sort_order(), 0),
            );
            keep_world_view_hit(&mut best, WorldViewPickOrder::Painter(sort_key), entity);
        }
    });
    best
}

/// Picks the world's tilemaps, which make it draw a 2D surface.
struct TilePicking;

impl WorldViewExtension for TilePicking {
    fn pick_2d(&self, context: &WorldViewContext<'_>, point: Vec2) -> Option<(WorldViewPickOrder, Entity)> {
        pick_tilemaps(context, point)
    }

    fn has_2d_surface(&self, world: &World) -> bool {
        let mut found = false;
        world.for_each_instance::<Tilemap2D>(IncludeInactive, |_, _| {
            found = true;
        });
        found
    }
}

const TILE_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap",
    order: 50,
    create: || Box::new(TilePicking),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILE_PICKING);
}
