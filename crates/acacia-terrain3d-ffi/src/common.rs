use acacia_core::HeightmapFormat;
use acacia_ecs::hierarchy::Children;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_terrain::engine::terrain3d as terrain_engine;
use acacia_terrain::{Terrain3D, TerrainTile, TerrainTileData, TerrainTileError, TileState};
use glam::UVec2;

/// Record why a tile call was refused and return its status code.
pub(super) fn tile_error_status(error: TerrainTileError) -> StatusCode {
    set_last_error(&error.to_string());
    match error {
        TerrainTileError::NotTerrain => StatusCode::ComponentNotFound,
        TerrainTileError::OutsideGrid
        | TerrainTileError::DataNotLoaded
        | TerrainTileError::ResolutionOverflow
        | TerrainTileError::HeightsLength
        | TerrainTileError::NonFiniteHeight
        | TerrainTileError::SplatsLength
        | TerrainTileError::HolesLength => StatusCode::InvalidArgument,
        TerrainTileError::Occupied => StatusCode::AlreadyExists,
        TerrainTileError::NotResident | TerrainTileError::NoTile | TerrainTileError::NotScripted => {
            StatusCode::InvalidHandle
        }
        TerrainTileError::NotSpawned | TerrainTileError::ReloadRaced => StatusCode::InternalError,
    }
}

pub(super) fn coord_in_grid(coord: UVec2, grid_size: UVec2) -> bool {
    coord.x < grid_size.x && coord.y < grid_size.y
}

pub(super) fn tile_state_to_u32(state: TileState) -> u32 {
    match state {
        TileState::Unloaded => 0,
        TileState::Loading => 1,
        TileState::Loaded => 2,
        TileState::Active => 3,
    }
}

pub(super) fn find_tile_child(
    world: &acacia_ecs::world::World,
    terrain_entity: acacia_core::Entity,
    coord: UVec2,
) -> Option<acacia_core::Entity> {
    let children = world.get_component::<Children>(terrain_entity)?;
    children
        .0
        .iter()
        .copied()
        .find(|child| world.get_component::<TerrainTile>(*child).map(|t| t.coord) == Some(coord))
}

pub(super) struct ResidentTileTerrain {
    pub(super) terrain: Terrain3D,
    pub(super) resolution: u32,
    pub(super) height_range: (f32, f32),
    pub(super) format: HeightmapFormat,
}

pub(super) fn resolve_resident_tile_terrain(
    world: &acacia_ecs::world::World,
    entity: FfiEntity,
    x: u32,
    y: u32,
) -> Result<ResidentTileTerrain, StatusCode> {
    let e = acacia_core::Entity::from(entity);
    if !world.is_alive(e) {
        set_last_error("terrain entity is dead");
        return Err(StatusCode::EntityDead);
    }
    let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
        set_last_error("entity has no Terrain3D component");
        return Err(StatusCode::ComponentNotFound);
    };
    let Some(data) = terrain.terrain_data().get() else {
        set_last_error("Terrain3D.terrain_data handle is not loaded");
        return Err(StatusCode::InvalidArgument);
    };
    let coord = UVec2::new(x, y);
    if !coord_in_grid(coord, terrain.grid_size()) {
        set_last_error("terrain tile coordinate is outside the grid");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(ResidentTileTerrain {
        resolution: terrain_engine::terrain_data_heightmap_resolution(&data),
        height_range: terrain_engine::terrain_data_height_range(&data),
        format: terrain_engine::terrain_data_heightmap_format(&data),
        terrain,
    })
}

pub(super) fn find_resident_tile(
    world: &acacia_ecs::world::World,
    terrain: &Terrain3D,
    entity: FfiEntity,
    x: u32,
    y: u32,
) -> Option<(acacia_core::Entity, acacia_loader::Handle<TerrainTileData>)> {
    let _ = terrain;
    let e = acacia_core::Entity::from(entity);
    let coord = UVec2::new(x, y);
    let child = find_tile_child(world, e, coord)?;
    let tile = world.get_component::<TerrainTile>(child)?;
    if !matches!(tile.state, TileState::Loaded | TileState::Active) {
        return None;
    }
    let handle = tile.tile_data.clone()?;
    Some((child, handle))
}
