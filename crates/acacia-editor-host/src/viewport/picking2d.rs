use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform2D};
use glam::Vec2;

use super::picking2d_geometry::terrain2d_world_hit;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewContext, WorldViewExtension, WorldViewExtensionProvider,
    WorldViewPickOrder, keep_world_view_hit,
};

/// The topmost Terrain2D at `world_pt` of the z = 0 plane, by the sort key
/// the 2D pass draws it in. Picking has no frame's atlas table, so it
/// encodes atlas index 0.
fn pick_terrain(
    renderer: &WorldViewContext<'_>,
    world_pt: Vec2,
) -> Option<(WorldViewPickOrder, Entity)> {
    let mut best = None;
    let mut consider = |key: u128, entity: Entity| {
        if renderer.entity_to_node.contains_key(&entity) {
            keep_world_view_hit(&mut best, WorldViewPickOrder::Painter(key), entity);
        }
    };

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

struct TerrainPickingExtension;

impl WorldViewExtension for TerrainPickingExtension {
    fn pick_2d(
        &self,
        context: &WorldViewContext<'_>,
        point: Vec2,
    ) -> Option<(WorldViewPickOrder, Entity)> {
        pick_terrain(context, point)
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static TERRAIN_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-editor",
    order: 50,
    create: || Box::new(TerrainPickingExtension),
};
