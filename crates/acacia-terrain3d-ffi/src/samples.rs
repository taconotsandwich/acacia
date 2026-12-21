use super::query_tiles::{collect_active_tile_data, collect_active_tile_data_with_splat};
use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::engine::terrain3d as terrain_engine;
use acacia_terrain::{
    Terrain3D, TileSampleData, TileSplatSample, is_hole_at_world_xz, try_sample_normal_world_xz,
    try_sample_splat_world_xz, try_sample_terrain_height_world_xz,
};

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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_try_sample_height(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_height: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_height.is_null() {
            return report("out_height", ArgError::Null { len: None });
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
            let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
                set_last_error("entity has no Terrain3D component");
                return StatusCode::ComponentNotFound;
            };
            let Some(terrain_data) = terrain.terrain_data().get() else {
                set_last_error("Terrain3D.terrain_data handle is not loaded");
                return StatusCode::InvalidArgument;
            };
            let active_tiles = collect_active_tile_data(world, e);
            let local_x = world_x - terrain.world_origin_xz().x;
            let local_z = world_z - terrain.world_origin_xz().y;
            let Some(height) = try_sample_terrain_height_world_xz(
                terrain.grid_size(),
                terrain.tile_world_size(),
                terrain_engine::terrain_data_height_range(&terrain_data),
                (local_x, local_z),
                |coord| {
                    let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                    Some(TileSampleData {
                        heightmap: &tile.1.heightmap,
                        format: terrain_engine::terrain_data_heightmap_format(&terrain_data),
                        hole_mask: Some(&tile.1.hole_mask),
                        resolution: terrain_engine::terrain_data_heightmap_resolution(&terrain_data),
                    })
                },
            ) else {
                set_last_error("terrain height is unavailable at the requested position");
                return StatusCode::InvalidArgument;
            };
            out_height.write(height);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Returns `1` if the world-space `(x, z)` position falls on a
/// terrain hole, `0` if the position is solid terrain, and `-1`
/// on any error (entity dead, no `Terrain3D`, tile not loaded, OOB).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_is_hole(entity: FfiEntity, world_x: f32, world_z: f32) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return -1;
            }
            let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
                return -1;
            };
            let local_x = world_x - terrain.world_origin_xz().x;
            let local_z = world_z - terrain.world_origin_xz().y;
            let active_tiles = collect_active_tile_data(world, e);
            let probe = is_hole_at_world_xz(
                terrain.grid_size(),
                terrain.tile_world_size(),
                (local_x, local_z),
                |coord| {
                    let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                    Some(TileSampleData {
                        heightmap: &tile.1.heightmap,
                        format: terrain
                            .terrain_data()
                            .get()
                            .map(|d| terrain_engine::terrain_data_heightmap_format(&d))
                            .unwrap_or(acacia_core::HeightmapFormat::R16Unorm),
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
    })
}

/// Sample the terrain surface normal at a world-space `(x, z)`
/// position, writing the three components into the provided out-
/// pointers. Returns [`StatusCode::Ok`] on success and a non-`Ok`
/// status when there is no terrain height at the requested position.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_sample_normal(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_nx: Out<'_, f32>,
    out_ny: Out<'_, f32>,
    out_nz: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_nx.is_null() {
            return report("out_nx", ArgError::Null { len: None });
        }
        if out_ny.is_null() {
            return report("out_ny", ArgError::Null { len: None });
        }
        if out_nz.is_null() {
            return report("out_nz", ArgError::Null { len: None });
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
            let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
                set_last_error("entity has no Terrain3D component");
                return StatusCode::ComponentNotFound;
            };
            let Some(terrain_data) = terrain.terrain_data().get() else {
                set_last_error("Terrain3D.terrain_data handle is not loaded");
                return StatusCode::InvalidArgument;
            };
            let active_tiles = collect_active_tile_data(world, e);
            let local_x = world_x - terrain.world_origin_xz().x;
            let local_z = world_z - terrain.world_origin_xz().y;
            if try_sample_terrain_height_world_xz(
                terrain.grid_size(),
                terrain.tile_world_size(),
                terrain_engine::terrain_data_height_range(&terrain_data),
                (local_x, local_z),
                |coord| {
                    let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                    Some(TileSampleData {
                        heightmap: &tile.1.heightmap,
                        format: terrain_engine::terrain_data_heightmap_format(&terrain_data),
                        hole_mask: Some(&tile.1.hole_mask),
                        resolution: terrain_engine::terrain_data_heightmap_resolution(&terrain_data),
                    })
                },
            )
            .is_none()
            {
                set_last_error("terrain normal is unavailable at the requested position");
                return StatusCode::InvalidArgument;
            }
            let Some(normal) = try_sample_normal_world_xz(
                terrain.grid_size(),
                terrain.tile_world_size(),
                terrain_engine::terrain_data_height_range(&terrain_data),
                (local_x, local_z),
                |coord| {
                    let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                    Some(TileSampleData {
                        heightmap: &tile.1.heightmap,
                        format: terrain_engine::terrain_data_heightmap_format(&terrain_data),
                        hole_mask: Some(&tile.1.hole_mask),
                        resolution: terrain_engine::terrain_data_heightmap_resolution(&terrain_data),
                    })
                },
            ) else {
                set_last_error("terrain normal is unavailable at the requested position");
                return StatusCode::InvalidArgument;
            };
            out_nx.write(normal.x);
            out_ny.write(normal.y);
            out_nz.write(normal.z);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain3d_sample_splat(
    entity: FfiEntity,
    world_x: f32,
    world_z: f32,
    out_weights: *mut f32,
    max_weights: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_weights` writable for `max_weights` floats, or
        // null with a zero `max_weights` to probe the layer count.
        let out_weights = match unsafe { out_slice(out_weights, max_weights) } {
            Ok(out_weights) => out_weights,
            Err(err) => {
                report("out_weights", err);
                return -1;
            }
        };
        if !world_x.is_finite() || !world_z.is_finite() {
            set_last_error("terrain splat position must be finite");
            return -1;
        }
        let result = with_world(|world| -> Result<([f32; 16], usize), i32> {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("terrain entity is dead");
                return Err(-1);
            }
            let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
                set_last_error("entity has no Terrain3D component");
                return Err(-1);
            };
            let Some(terrain_data) = terrain.terrain_data().get() else {
                set_last_error("Terrain3D.terrain_data handle is not loaded");
                return Err(-1);
            };
            let layer_count = terrain_engine::terrain_data_layers(&terrain_data).len().min(16);
            let height_tiles = collect_active_tile_data(world, e);
            let active_tiles = collect_active_tile_data_with_splat(world, e);
            let local_x = world_x - terrain.world_origin_xz().x;
            let local_z = world_z - terrain.world_origin_xz().y;
            if try_sample_terrain_height_world_xz(
                terrain.grid_size(),
                terrain.tile_world_size(),
                terrain_engine::terrain_data_height_range(&terrain_data),
                (local_x, local_z),
                |coord| {
                    let tile = height_tiles.iter().find(|(c, _)| *c == coord)?;
                    Some(TileSampleData {
                        heightmap: &tile.1.heightmap,
                        format: terrain_engine::terrain_data_heightmap_format(&terrain_data),
                        hole_mask: Some(&tile.1.hole_mask),
                        resolution: terrain_engine::terrain_data_heightmap_resolution(&terrain_data),
                    })
                },
            )
            .is_none()
            {
                set_last_error("terrain splat is unavailable at the requested position");
                return Err(-1);
            }
            let Some(weights) = try_sample_splat_world_xz(
                terrain.grid_size(),
                terrain.tile_world_size(),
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
        if out_weights.is_empty() {
            return layer_count as i32;
        }
        copy_truncating(out_weights, &weights[..layer_count]).written as i32
    })
}
