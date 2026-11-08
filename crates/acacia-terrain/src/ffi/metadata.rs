use crate::Terrain3D;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, FfiTerrainPhysics, StatusCode, report};

/// Returns the cached `(min, max)` height range from the loaded
/// `TerrainData`, written into the two `f32` out-pointers. Returns
/// [`StatusCode::Ok`] on success.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_get_height_range(
    entity: FfiEntity,
    out_min: Out<'_, f32>,
    out_max: Out<'_, f32>,
) -> StatusCode {
    let out_min = match required(out_min) {
        Ok(out_min) => out_min,
        Err(err) => return report("out_min", err),
    };
    let out_max = match required(out_max) {
        Ok(out_max) => out_max,
        Err(err) => return report("out_max", err),
    };
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e) else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::InvalidArgument;
        };
        let Some(data) = terrain.terrain_data.get() else {
            set_last_error("Terrain3D.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        out_min.write(data.height_range.0);
        out_max.write(data.height_range.1);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InvalidArgument
    })
}

/// Returns the terrain's grid size `(width, height)` into the two
/// `u32` out-pointers. Returns [`StatusCode::Ok`] on success.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_get_grid_size(
    entity: FfiEntity,
    out_width: Out<'_, u32>,
    out_height: Out<'_, u32>,
) -> StatusCode {
    let out_width = match required(out_width) {
        Ok(out_width) => out_width,
        Err(err) => return report("out_width", err),
    };
    let out_height = match required(out_height) {
        Ok(out_height) => out_height,
        Err(err) => return report("out_height", err),
    };
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e) else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::InvalidArgument;
        };
        out_width.write(terrain.grid_size.x);
        out_height.write(terrain.grid_size.y);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InvalidArgument
    })
}

/// Returns the number of layers configured on the loaded
/// `TerrainData`, or `-1` on error (entity dead, no Terrain3D, data
/// not loaded).
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_get_layer_count(entity: FfiEntity) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return -1;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e) else {
            return -1;
        };
        let Some(data) = terrain.terrain_data.get() else {
            return -1;
        };
        data.layers.len() as i32
    })
    .unwrap_or(-1)
}

/// Returns the terrain's `tile_world_size` (metres per tile edge),
/// or `0.0` on error.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_get_tile_world_size(entity: FfiEntity) -> f32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0.0;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e) else {
            return 0.0;
        };
        terrain.tile_world_size
    })
    .unwrap_or(0.0)
}

/// Returns the loaded `TerrainData`'s heightmap and splatmap
/// resolutions (texels per tile edge) into the two `u32` out-pointers.
/// Returns [`StatusCode::Ok`] on success.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_get_resolutions(
    entity: FfiEntity,
    out_heightmap: Out<'_, u32>,
    out_splatmap: Out<'_, u32>,
) -> StatusCode {
    let out_heightmap = match required(out_heightmap) {
        Ok(out_heightmap) => out_heightmap,
        Err(err) => return report("out_heightmap", err),
    };
    let out_splatmap = match required(out_splatmap) {
        Ok(out_splatmap) => out_splatmap,
        Err(err) => return report("out_splatmap", err),
    };
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e) else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::InvalidArgument;
        };
        let Some(data) = terrain.terrain_data.get() else {
            set_last_error("Terrain3D.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        out_heightmap.write(data.heightmap_resolution);
        out_splatmap.write(data.splatmap_resolution);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InvalidArgument
    })
}

/// Returns the loaded `TerrainData`'s collider material and collision
/// groups, the values the physics sync writes onto every tile collider.
/// Returns [`StatusCode::Ok`] on success.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_get_physics(
    entity: FfiEntity,
    out: Out<'_, FfiTerrainPhysics>,
) -> StatusCode {
    let out = match required(out) {
        Ok(out) => out,
        Err(err) => return report("out", err),
    };
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world.get_component::<Terrain3D>(e) else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::ComponentNotFound;
        };
        let Some(data) = terrain.terrain_data.get() else {
            set_last_error("Terrain3D.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        out.write(FfiTerrainPhysics {
            friction: data.friction,
            restitution: data.restitution,
            collision_groups_membership: data.collision_groups_membership,
            collision_groups_filter: data.collision_groups_filter,
        });
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
