use acacia_ecs::hierarchy::Children;
use acacia_terrain::{HoleMask, TerrainTile, TileState};
use glam::UVec2;

pub(super) fn collect_active_tile_data(
    world: &acacia_ecs::world::World,
    terrain_entity: acacia_core::Entity,
) -> Vec<(UVec2, ActiveTileSample)> {
    let mut out = Vec::new();
    let child_entities: Vec<acacia_core::Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(children) => children.0.iter().copied().collect(),
        None => return out,
    };
    for child in child_entities {
        let Some(tile) = world.get_component::<TerrainTile>(child) else {
            continue;
        };
        if tile.state != TileState::Active {
            continue;
        }
        let Some(handle) = tile.tile_data.as_ref() else {
            continue;
        };
        let Some(tile_data) = handle.get() else {
            continue;
        };
        out.push((
            tile.coord,
            ActiveTileSample {
                heightmap: acacia_terrain::engine::terrain3d::terrain_tile_data_heightmap(&tile_data).to_vec(),
                hole_mask: acacia_terrain::engine::terrain3d::terrain_tile_data_hole_mask(&tile_data).clone(),
            },
        ));
    }
    out
}

pub(super) fn collect_active_tile_data_with_splat(
    world: &acacia_ecs::world::World,
    terrain_entity: acacia_core::Entity,
) -> Vec<(UVec2, ActiveTileSplatSample)> {
    let mut out = Vec::new();
    let child_entities: Vec<acacia_core::Entity> = match world.get_component::<Children>(terrain_entity) {
        Some(children) => children.0.iter().copied().collect(),
        None => return out,
    };
    for child in child_entities {
        let Some(tile) = world.get_component::<TerrainTile>(child) else {
            continue;
        };
        if tile.state != TileState::Active {
            continue;
        }
        let Some(handle) = tile.tile_data.as_ref() else {
            continue;
        };
        let Some(tile_data) = handle.get() else {
            continue;
        };
        let resolution = acacia_terrain::engine::terrain3d::terrain_tile_data_hole_mask(&tile_data).resolution();
        out.push((
            tile.coord,
            ActiveTileSplatSample {
                chunks: acacia_terrain::engine::terrain3d::terrain_tile_data_splatmaps(&tile_data).to_vec(),
                resolution,
            },
        ));
    }
    out
}

pub(super) struct ActiveTileSample {
    pub(super) heightmap: Vec<u8>,
    pub(super) hole_mask: HoleMask,
}

pub(super) struct ActiveTileSplatSample {
    pub(super) chunks: Vec<Vec<u8>>,
    pub(super) resolution: u32,
}
