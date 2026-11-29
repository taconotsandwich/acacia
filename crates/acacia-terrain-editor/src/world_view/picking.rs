//! Picking the World View's terrains in its 2D layer, and the 2D surface
//! they draw on.

use acacia_core::Entity;
use acacia_ecs::{Active, GlobalTransform2D, IncludeInactive, World};
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewPickOrder,
    keep_world_view_hit,
};
use acacia_terrain::terrain2d::{ShapeMeshCache, Terrain2D};
use glam::Vec2;

use super::geometry::terrain2d_world_hit;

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
        .for_each_instance::<Terrain2D>(Active, |entity, terrain| {
            let Some(cache) = renderer.world.get_component::<ShapeMeshCache>(entity) else {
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

/// Picks the World View's terrains, and gives it a 2D surface while the
/// world holds any Terrain2D, active or not.
struct TerrainPicking;

impl WorldViewExtension for TerrainPicking {
    fn pick_2d(
        &self,
        context: &WorldViewContext<'_>,
        point: Vec2,
    ) -> Option<(WorldViewPickOrder, Entity)> {
        pick_terrain(context, point)
    }

    fn has_2d_surface(&self, world: &World) -> bool {
        let mut found = false;
        world.for_each_instance::<Terrain2D>(IncludeInactive, |_, _| {
            found = true;
        });
        found
    }
}

const TERRAIN_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-terrain2d",
    order: 50,
    create: || Box::new(TerrainPicking),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TERRAIN_PICKING);
}
