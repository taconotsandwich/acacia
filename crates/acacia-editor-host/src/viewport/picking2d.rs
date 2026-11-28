use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform2D};
use glam::Vec2;

#[cfg(feature = "editor-package-acacia-terrain2d")]
use super::picking2d_geometry::terrain2d_world_hit;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::tilemap_world_hit;
#[cfg(feature = "editor-package-acacia-tilemap")]
use crate::world_view::extensions::resolve_world_view_asset;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewContext, WorldViewExtension, WorldViewExtensionProvider,
    WorldViewPickOrder, keep_world_view_hit,
};

/// The topmost tilemap or Terrain2D at `world_pt` of the z = 0 plane, by the
/// sort key the 2D pass draws it in. Picking has no frame's atlas table, so
/// it encodes atlas index 0.
fn pick_tiles_and_terrain(
    renderer: &WorldViewContext<'_>,
    world_pt: Vec2,
) -> Option<(WorldViewPickOrder, Entity)> {
    let mut best = None;
    let mut consider = |key: u128, entity: Entity| {
        if renderer.entity_to_node.contains_key(&entity) {
            keep_world_view_hit(&mut best, WorldViewPickOrder::Painter(key), entity);
        }
    };

    #[cfg(feature = "editor-package-acacia-tilemap")]
    {
        let ppu = renderer
            .world
            .get_resource::<acacia_render2d::PixelsPerUnit>()
            .map(|ppu| *ppu)
            .unwrap_or_default();
        renderer
            .world
            .for_each_instance::<acacia_tilemap::Tilemap2D>(Active, |entity, tilemap| {
                let Some(transform) = renderer.world.get_component::<GlobalTransform2D>(entity)
                else {
                    return;
                };
                let Some(tile_size) = resolve_world_view_asset(renderer.world, tilemap.tileset())
                    .map(|tileset| tileset.tile_size)
                else {
                    return;
                };
                // Tilemaps honour only their transform position (rotation/scale
                // are out of scope per the 2D spec). Hit-testing is
                // cell-precise: only an occupied tile cell counts, so a
                // higher-layer map's empty cells fall through to whatever
                // renders beneath them.
                if tilemap_world_hit(
                    world_pt,
                    transform.position,
                    tilemap,
                    tile_size,
                    ppu.0.abs().max(f32::EPSILON),
                ) {
                    consider(
                        acacia_tilemap::encode_tilemap_sort_key(
                            tilemap.sort_layer,
                            tilemap.sort_order,
                            0,
                        ),
                        entity,
                    );
                }
            });
    }

    #[cfg(feature = "editor-package-acacia-terrain2d")]
    renderer
        .world
        .for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(Active, |entity, terrain| {
            let Some(cache) = renderer
                .world
                .get_component::<acacia_terrain::terrain2d::ShapeMeshCache>(entity)
            else {
                return;
            };
            // The render path draws a Terrain2D without a transform at the
            // origin, so picking places it there too.
            let transform = renderer
                .world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| *transform)
                .unwrap_or_default();
            if terrain2d_world_hit(world_pt, &transform, &cache.mesh) {
                consider(
                    acacia_render2d::sort_key::encode(
                        terrain.sort_layer,
                        true,
                        terrain.sort_order,
                        0.0,
                        0,
                        0,
                    ),
                    entity,
                );
            }
        });

    best
}

struct TilePickingExtension;

impl WorldViewExtension for TilePickingExtension {
    fn pick_2d(
        &self,
        context: &WorldViewContext<'_>,
        point: Vec2,
    ) -> Option<(WorldViewPickOrder, Entity)> {
        pick_tiles_and_terrain(context, point)
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static TILE_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-editor",
    order: 50,
    create: || Box::new(TilePickingExtension),
};
