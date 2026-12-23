use acacia_ecs::hierarchy::Children;
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_terrain::{Terrain3D, TerrainSurface, TerrainTile};

/// The surface of the terrain `entity` over its `TerrainTile` children, the
/// value every sampling export queries. Reports why there is none.
pub(super) fn terrain_surface(world: &World, entity: acacia_core::Entity) -> Result<TerrainSurface, StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("terrain entity is dead");
        return Err(StatusCode::EntityDead);
    }
    let Some(terrain) = world.get_component::<Terrain3D>(entity) else {
        set_last_error("entity has no Terrain3D component");
        return Err(StatusCode::ComponentNotFound);
    };
    let children: Vec<acacia_core::Entity> = world
        .get_component::<Children>(entity)
        .map(|children| children.0.iter().copied().collect())
        .unwrap_or_default();
    let tiles = children
        .into_iter()
        .filter_map(|child| world.get_component::<TerrainTile>(child));
    TerrainSurface::new(&terrain, tiles).ok_or_else(|| {
        set_last_error("Terrain3D.terrain_data handle is not loaded");
        StatusCode::InvalidArgument
    })
}
