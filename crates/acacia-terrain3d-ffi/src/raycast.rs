use super::surface::terrain_surface;
use acacia_ffi_abi::Out;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use glam::Vec3;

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
        let Some(surface) = with_world(|world| terrain_surface(world, acacia_core::Entity::from(entity))) else {
            set_last_error("no world pointer set");
            return -1;
        };
        let Ok(surface) = surface else {
            return -1;
        };
        let hit = surface.raycast(
            Vec3::new(origin_x, origin_y, origin_z),
            Vec3::new(direction_x, direction_y, direction_z),
            max_distance,
            step_size,
        );
        match hit {
            None => 0,
            Some(hit) => {
                let outputs = [
                    (out_hit_x, hit.position.x),
                    (out_hit_y, hit.position.y),
                    (out_hit_z, hit.position.z),
                    (out_normal_x, hit.normal.x),
                    (out_normal_y, hit.normal.y),
                    (out_normal_z, hit.normal.z),
                    (out_distance, hit.distance),
                ];
                for (out, value) in outputs {
                    out.write(value);
                }
                1
            }
        }
    })
}
