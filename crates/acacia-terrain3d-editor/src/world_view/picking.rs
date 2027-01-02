//! Picking the World View's 3D terrains along a ray.

use acacia_core::engine::ToGlam;
use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::hierarchy::Children;
use acacia_ecs::{Active, World, WorldTransform3D};
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension, WorldViewExtensionProvider};
use acacia_terrain::engine::terrain3d::{
    terrain_data_heightmap_format, terrain_data_heightmap_resolution, terrain_tile_data_heightmap,
    terrain_tile_data_hole_mask,
};
use acacia_terrain::{Terrain3D, TerrainTile, TerrainTileData, TileSampleData, TileState};
use glam::{Mat4, UVec2, Vec3};

use crate::raycast::raycast_terrain_world;

fn nearest_terrain3d_hit(context: &WorldViewContext<'_>, origin: Vec3, direction: Vec3) -> Option<(f32, Entity)> {
    let world = context.world;
    let mut nearest: Option<(f32, Entity)> = None;

    world.for_each_instance::<Terrain3D>(Active, |entity, terrain| {
        if !context.entity_to_node.contains_key(&entity) {
            return;
        }
        let Some(terrain_data) = terrain.terrain_data_handle().get() else {
            return;
        };
        let world_matrix = world
            .get_component::<WorldTransform3D>(entity)
            .map(|transform| {
                Mat4::from_scale_rotation_translation(
                    transform.scale().to_glam(),
                    transform.rotation().to_glam(),
                    transform.position().to_glam(),
                )
            })
            .unwrap_or(Mat4::IDENTITY);
        let tiles = collect_active_tiles(world, entity);
        if tiles.is_empty() {
            return;
        }

        let format = terrain_data_heightmap_format(&terrain_data);
        let resolution = terrain_data_heightmap_resolution(&terrain_data);
        let hit = raycast_terrain_world(
            &terrain_data,
            world_matrix,
            terrain.world_origin_xz().to_glam(),
            origin,
            direction,
            f32::INFINITY,
            |coord| {
                tiles.get(&coord).map(|tile_data| TileSampleData {
                    heightmap: terrain_tile_data_heightmap(tile_data),
                    format,
                    resolution,
                    hole_mask: Some(terrain_tile_data_hole_mask(tile_data)),
                })
            },
        );
        if let Some(hit) = hit
            && nearest.is_none_or(|(best, _)| hit.distance < best)
        {
            nearest = Some((hit.distance, entity));
        }
    });

    nearest
}

fn collect_active_tiles(world: &World, terrain_entity: Entity) -> HashMap<UVec2, Arc<TerrainTileData>> {
    let Some(children) = world.get_component::<Children>(terrain_entity) else {
        return HashMap::new();
    };
    let mut tiles = HashMap::new();
    for &child in &children.0 {
        let Some(tile) = world.get_component::<TerrainTile>(child) else {
            continue;
        };
        if !matches!(tile.state, TileState::Loaded | TileState::Active) {
            continue;
        }
        if let Some(tile_data) = tile.tile_data.as_ref().and_then(|handle| handle.get()) {
            tiles.insert(tile.coord, tile_data);
        }
    }
    tiles
}

struct Terrain3dPicking;

impl WorldViewExtension for Terrain3dPicking {
    fn pick_ray(&self, context: &WorldViewContext<'_>, origin: Vec3, direction: Vec3) -> Option<(f32, Entity)> {
        nearest_terrain3d_hit(context, origin, direction)
    }
}

const TERRAIN3D_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: crate::PACKAGE,
    order: 85,
    create: || Box::new(Terrain3dPicking),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TERRAIN3D_PICKING);
}
