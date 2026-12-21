use super::query_tiles::collect_active_tile_data;
use acacia_ffi_abi::Out;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_terrain::engine::terrain3d as terrain_engine;
use acacia_terrain::{Terrain3D, TileSampleData, raycast_terrain};

type TerrainRaycastHit = (glam::Vec3, glam::Vec3, f32);
type TerrainRaycastResult = Option<Result<Option<TerrainRaycastHit>, i32>>;

/// Cast a ray against the terrain. On hit, writes the world-space
/// hit position into `out_hit_*`, the surface normal into
/// `out_normal_*`, and the ray distance into `out_distance`. Returns
/// `1` on hit, `0` on miss, `-1` on error (dead entity, no
/// `Terrain3D`, invalid inputs).
///
/// `direction` does not need to be normalised; the function
/// normalises internally so `max_distance` is in world metres.
/// `step_size` controls the stepped-intersection granularity; pass
/// `tile_world_size / heightmap_resolution` for the default.
///
/// Every `out_*` is optional: pass null for outputs you don't need.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_terrain3d_raycast(
    entity: FfiEntity,
    origin_x: f32,
    origin_y: f32,
    origin_z: f32,
    direction_x: f32,
    direction_y: f32,
    direction_z: f32,
    max_distance: f32,
    step_size: f32,
    out_hit_x: Out<'_, f32>,
    out_hit_y: Out<'_, f32>,
    out_hit_z: Out<'_, f32>,
    out_normal_x: Out<'_, f32>,
    out_normal_y: Out<'_, f32>,
    out_normal_z: Out<'_, f32>,
    out_distance: Out<'_, f32>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        let result: TerrainRaycastResult = with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return Err(-1);
            }
            let Some(terrain) = world.get_component::<Terrain3D>(e).map(|terrain| terrain.clone()) else {
                return Err(-1);
            };
            let Some(terrain_data) = terrain.terrain_data().get() else {
                return Err(-1);
            };
            let active_tiles = collect_active_tile_data(world, e);
            let local_origin = glam::Vec3::new(
                origin_x - terrain.world_origin_xz().x,
                origin_y,
                origin_z - terrain.world_origin_xz().y,
            );
            let dir = glam::Vec3::new(direction_x, direction_y, direction_z);
            let hit = raycast_terrain(
                terrain.grid_size(),
                terrain.tile_world_size(),
                terrain_engine::terrain_data_height_range(&terrain_data),
                local_origin,
                dir,
                max_distance,
                step_size,
                |coord| {
                    let tile = active_tiles.iter().find(|(c, _)| *c == coord)?;
                    Some(TileSampleData {
                        heightmap: &tile.1.heightmap,
                        format: terrain_engine::terrain_data_heightmap_format(&terrain_data),
                        hole_mask: Some(&tile.1.hole_mask),
                        resolution: terrain_engine::terrain_data_heightmap_resolution(&terrain_data),
                    })
                },
            );
            Ok(hit.map(|hit| {
                (
                    glam::Vec3::new(
                        hit.position.x + terrain.world_origin_xz().x,
                        hit.position.y,
                        hit.position.z + terrain.world_origin_xz().y,
                    ),
                    hit.normal,
                    hit.distance,
                )
            }))
        });
        let result = match result {
            Some(inner) => inner,
            None => {
                set_last_error("no world pointer set");
                return -1;
            }
        };
        match result {
            Err(code) => code,
            Ok(Some((pos, normal, dist))) => {
                let outputs = [
                    (out_hit_x, pos.x),
                    (out_hit_y, pos.y),
                    (out_hit_z, pos.z),
                    (out_normal_x, normal.x),
                    (out_normal_y, normal.y),
                    (out_normal_z, normal.z),
                    (out_distance, dist),
                ];
                for (out, value) in outputs {
                    out.write(value);
                }
                1
            }
            Ok(None) => 0,
        }
    })
}
