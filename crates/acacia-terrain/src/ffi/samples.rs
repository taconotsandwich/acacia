use super::query_tiles::{collect_active_tile_data, collect_active_tile_data_with_splat};
use crate::{
    Terrain3D, TileSampleData, TileSplatSample, is_hole_at_world_xz, try_sample_normal_world_xz,
    try_sample_splat_world_xz, try_sample_terrain_height_world_xz,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Try to sample the terrain height at a world-space `(x, z)`
/// position, writing the result to `out_height` on success.
///
/// Returns:
/// - `Ok` when a finite height was written.
/// - `InvalidArgument` when the query has no terrain height
///   (out-of-bounds, hole vertex, unloaded tile/data, invalid
///   coordinates, or null out pointer).
/// - `EntityDead` when the entity is dead.
/// - `ComponentNotFound` when the entity has no `Terrain3D` component.
/// - `InternalError` when no world pointer is installed.
///
/// # Safety
///
/// `out_height` must point to one writable `f32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain_try_sample_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_height: *mut f32,
) -> StatusCode {
    if out_height.is_null() {
        set_last_error("null out_height pointer");
        return StatusCode::InvalidArgument;
    }
    if !world_x.is_finite() || !world_z.is_finite() {
        set_last_error("terrain sample position must be finite");
        return StatusCode::InvalidArgument;
    }

    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world
            .get_component::<Terrain3D>(e)
            .map(|terrain| terrain.clone())
        else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::ComponentNotFound;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            set_last_error("Terrain3D.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        let active_tiles = collect_active_tile_data(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        let Some(height) = try_sample_terrain_height_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        ) else {
            set_last_error("terrain height is unavailable at the requested position");
            return StatusCode::InvalidArgument;
        };
        unsafe {
            *out_height = height;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Returns `1` if the world-space `(x, z)` position falls on a
/// terrain hole, `0` if the position is solid terrain, and `-1`
/// on any error (entity dead, no `Terrain3D`, tile not loaded, OOB).
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain_is_hole(entity: FfiEntity, world_x: f32, world_z: f32) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return -1;
        }
        let Some(terrain) = world
            .get_component::<Terrain3D>(e)
            .map(|terrain| terrain.clone())
        else {
            return -1;
        };
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        let active_tiles = collect_active_tile_data(world, e);
        let probe = is_hole_at_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain
                        .terrain_data
                        .get()
                        .map(|d| d.heightmap_format)
                        .unwrap_or(crate::HeightmapFormat::R16Unorm),
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: tile.1.hole_mask.resolution(),
                })
            },
        );
        match probe {
            Some(true) => 1,
            Some(false) => 0,
            None => -1,
        }
    })
    .unwrap_or(-1)
}

/// Sample the terrain surface normal at a world-space `(x, z)`
/// position, writing the three components into the provided out-
/// pointers. Returns [`StatusCode::Ok`] on success and a non-`Ok`
/// status when there is no terrain height at the requested position.
///
/// # Safety
///
/// `out_nx`, `out_ny`, `out_nz` must each point to one writable `f32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain_sample_normal(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_nx: *mut f32,
    out_ny: *mut f32,
    out_nz: *mut f32,
) -> StatusCode {
    if out_nx.is_null() || out_ny.is_null() || out_nz.is_null() {
        set_last_error("null out_nx/ny/nz pointer");
        return StatusCode::InvalidArgument;
    }
    if !world_x.is_finite() || !world_z.is_finite() {
        set_last_error("terrain normal position must be finite");
        return StatusCode::InvalidArgument;
    }
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return StatusCode::EntityDead;
        }
        let Some(terrain) = world
            .get_component::<Terrain3D>(e)
            .map(|terrain| terrain.clone())
        else {
            set_last_error("entity has no Terrain3D component");
            return StatusCode::ComponentNotFound;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            set_last_error("Terrain3D.terrain_data handle is not loaded");
            return StatusCode::InvalidArgument;
        };
        let active_tiles = collect_active_tile_data(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        if try_sample_terrain_height_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        )
        .is_none()
        {
            set_last_error("terrain normal is unavailable at the requested position");
            return StatusCode::InvalidArgument;
        }
        let Some(normal) = try_sample_normal_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        ) else {
            set_last_error("terrain normal is unavailable at the requested position");
            return StatusCode::InvalidArgument;
        };
        unsafe {
            *out_nx = normal.x;
            *out_ny = normal.y;
            *out_nz = normal.z;
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// Sample the per-layer splatmap weights at a world `(x, z)`
/// position. Writes up to `min(max_weights, layer_count)` floats
/// into `out_weights`. Returns the number of weights actually
/// written, or `-1` on error.
///
/// Pass `max_weights == 0` with a null `out_weights` pointer to
/// probe the terrain's layer count without copying anything.
///
/// # Safety
///
/// `out_weights` must point to at least `max_weights` writable
/// `f32` slots when `max_weights > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain_sample_splat(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_weights: *mut f32,
    max_weights: i32,
) -> i32 {
    if max_weights < 0 || (max_weights > 0 && out_weights.is_null()) {
        set_last_error("null out_weights buffer or negative max_weights");
        return -1;
    }
    if !world_x.is_finite() || !world_z.is_finite() {
        set_last_error("terrain splat position must be finite");
        return -1;
    }
    let result = with_world(|world| -> Result<([f32; 16], i32), i32> {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("terrain entity is dead");
            return Err(-1);
        }
        let Some(terrain) = world
            .get_component::<Terrain3D>(e)
            .map(|terrain| terrain.clone())
        else {
            set_last_error("entity has no Terrain3D component");
            return Err(-1);
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            set_last_error("Terrain3D.terrain_data handle is not loaded");
            return Err(-1);
        };
        let layer_count = terrain_data.layers.len().min(16) as i32;
        let height_tiles = collect_active_tile_data(world, e);
        let active_tiles = collect_active_tile_data_with_splat(world, e);
        let local_x = world_x - terrain.world_origin_xz.x;
        let local_z = world_z - terrain.world_origin_xz.y;
        if try_sample_terrain_height_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            terrain_data.height_range,
            (local_x, local_z),
            |coord| {
                let tile = height_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSampleData {
                    heightmap: &tile.1.heightmap,
                    format: terrain_data.heightmap_format,
                    hole_mask: Some(&tile.1.hole_mask),
                    resolution: terrain_data.heightmap_resolution,
                })
            },
        )
        .is_none()
        {
            set_last_error("terrain splat is unavailable at the requested position");
            return Err(-1);
        }
        let Some(weights) = try_sample_splat_world_xz(
            terrain.grid_size,
            terrain.tile_world_size,
            (local_x, local_z),
            |coord| {
                let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                Some(TileSplatSample {
                    chunks: &tile.1.chunks,
                    resolution: tile.1.resolution,
                })
            },
        ) else {
            set_last_error("terrain splat is unavailable at the requested position");
            return Err(-1);
        };
        Ok((weights, layer_count))
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(-1)
    });
    let Ok((weights, layer_count)) = result else {
        return -1;
    };
    if max_weights == 0 {
        return layer_count;
    }
    let n = (max_weights as usize).min(layer_count as usize);
    if n > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(weights.as_ptr(), out_weights, n);
        }
    }
    n as i32
}
