use crate::ffi_types::FfiTerrainPhysics;
use acacia_core::engine::unsigned_size;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_terrain::Terrain3D;
use acacia_terrain::engine::terrain3d as terrain_engine;
use acacia_terrain::engine::terrain3d::TerrainDataHandle;

/// Returns the cached `(min, max)` height range from the loaded
/// `TerrainData`, written into the two `f32` out-pointers. Returns
/// [`StatusCode::Ok`] on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_height_range(
    entity: FfiEntity,
    out_min: Out<'_, f32>,
    out_max: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_min.is_null() {
            return report("out_min", ArgError::Null { len: None });
        }
        if out_max.is_null() {
            return report("out_max", ArgError::Null { len: None });
        }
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
            let Some(data) = terrain.terrain_data_handle().get() else {
                set_last_error("Terrain3D.terrain_data handle is not loaded");
                return StatusCode::InvalidArgument;
            };
            let height_range = terrain_engine::terrain_data_height_range(&data);
            out_min.write(height_range.0);
            out_max.write(height_range.1);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InvalidArgument
        })
    })
}

/// Returns the terrain's grid size `(width, height)` into the two
/// `u32` out-pointers. Returns [`StatusCode::Ok`] on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_grid_size(
    entity: FfiEntity,
    out_width: Out<'_, u32>,
    out_height: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        if out_height.is_null() {
            return report("out_height", ArgError::Null { len: None });
        }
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
            let [width, height] = unsigned_size(terrain.grid_size());
            out_width.write(width);
            out_height.write(height);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InvalidArgument
        })
    })
}

/// Returns the number of layers configured on the loaded
/// `TerrainData`, or `-1` on error (entity dead, no Terrain3D, data
/// not loaded).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_layer_count(entity: FfiEntity) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return -1;
            }
            let Some(terrain) = world.get_component::<Terrain3D>(e) else {
                return -1;
            };
            let Some(data) = terrain.terrain_data_handle().get() else {
                return -1;
            };
            terrain_engine::terrain_data_layers(&data).len() as i32
        })
        .unwrap_or(-1)
    })
}

/// Returns the terrain's `tile_world_size` (metres per tile edge),
/// or `0.0` on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_tile_world_size(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return 0.0;
            }
            let Some(terrain) = world.get_component::<Terrain3D>(e) else {
                return 0.0;
            };
            terrain.tile_world_size()
        })
        .unwrap_or(0.0)
    })
}

/// Returns the loaded `TerrainData`'s heightmap and splatmap
/// resolutions (texels per tile edge) into the two `u32` out-pointers.
/// Returns [`StatusCode::Ok`] on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_resolutions(
    entity: FfiEntity,
    out_heightmap: Out<'_, u32>,
    out_splatmap: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_heightmap.is_null() {
            return report("out_heightmap", ArgError::Null { len: None });
        }
        if out_splatmap.is_null() {
            return report("out_splatmap", ArgError::Null { len: None });
        }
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
            let Some(data) = terrain.terrain_data_handle().get() else {
                set_last_error("Terrain3D.terrain_data handle is not loaded");
                return StatusCode::InvalidArgument;
            };
            out_heightmap.write(terrain_engine::terrain_data_heightmap_resolution(&data));
            out_splatmap.write(terrain_engine::terrain_data_splatmap_resolution(&data));
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InvalidArgument
        })
    })
}

/// Returns the loaded `TerrainData`'s collider material and collision
/// filter, the values the physics sync writes onto every tile collider.
/// Returns [`StatusCode::Ok`] on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain3d_get_physics(entity: FfiEntity, out: Out<'_, FfiTerrainPhysics>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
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
            let (Some(friction), Some(restitution), Some(filter)) =
                (terrain.friction(), terrain.restitution(), terrain.collision_filter())
            else {
                set_last_error("Terrain3D.terrain_data handle is not loaded");
                return StatusCode::InvalidArgument;
            };
            out.write(FfiTerrainPhysics {
                friction,
                restitution,
                collision_membership: filter.membership.value(),
                collision_mask: filter.mask.value(),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
