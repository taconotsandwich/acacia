//! Shared world-space terrain raycasting for viewport picking and
//! `Acacia.Editor.Session.Terrain3D.Query`.

use acacia_terrain::engine::terrain3d::{
    terrain_data_grid_size, terrain_data_height_range, terrain_data_heightmap_resolution, terrain_data_tile_world_size,
};
use acacia_terrain::{TerrainData, TileSampleData, raycast_terrain};
use glam::{Mat3, Mat4, UVec2, Vec2, Vec3};

/// World-space intersection result against a 3D terrain surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainWorldRaycastHit {
    pub position: Vec3,
    pub normal: Vec3,
    pub distance: f32,
    pub height: f32,
}

/// Raycast a world-space ray against a `Terrain3D` described by `terrain_data`,
/// `world_matrix`, and `world_origin_xz`.
///
/// Clips the transformed local ray to the terrain's local AABB so infinite
/// `max_world_distance` is handled cleanly in bounded steps and rays outside
/// the terrain reject immediately. Holes in the terrain are never reported as
/// hits.
#[allow(clippy::too_many_arguments)]
pub fn raycast_terrain_world<'a, F>(
    terrain_data: &TerrainData,
    world_matrix: Mat4,
    world_origin_xz: Vec2,
    world_origin: Vec3,
    world_direction: Vec3,
    max_world_distance: f32,
    tile_lookup: F,
) -> Option<TerrainWorldRaycastHit>
where
    F: Fn(UVec2) -> Option<TileSampleData<'a>>,
{
    if !world_origin.is_finite()
        || !world_direction.is_finite()
        || !world_origin_xz.is_finite()
        || max_world_distance.is_nan()
        || max_world_distance <= 0.0
    {
        return None;
    }
    let dir_world = world_direction.normalize_or_zero();
    if dir_world.length_squared() < 1e-8 {
        return None;
    }

    let det = world_matrix.determinant();
    if !det.is_finite() || det.abs() <= 1e-12 {
        return None;
    }
    let inv_world = world_matrix.inverse();
    if !mat4_is_finite(inv_world) {
        return None;
    }

    let grid_size = terrain_data_grid_size(terrain_data);
    let tile_world_size = terrain_data_tile_world_size(terrain_data);
    let height_range = terrain_data_height_range(terrain_data);
    let resolution = terrain_data_heightmap_resolution(terrain_data);
    if grid_size.x == 0
        || grid_size.y == 0
        || !tile_world_size.is_finite()
        || tile_world_size <= 0.0
        || !height_range.0.is_finite()
        || !height_range.1.is_finite()
        || height_range.1 < height_range.0
        || resolution < 2
    {
        return None;
    }

    let origin_node = inv_world.transform_point3(world_origin);
    let origin_local = Vec3::new(
        origin_node.x - world_origin_xz.x,
        origin_node.y,
        origin_node.z - world_origin_xz.y,
    );
    let dir_local_raw = inv_world.transform_vector3(dir_world);
    let local_speed = dir_local_raw.length();
    if !origin_local.is_finite() || !local_speed.is_finite() || local_speed <= 1e-8 {
        return None;
    }
    let dir_local = dir_local_raw / local_speed;
    let max_local_distance = if max_world_distance.is_finite() {
        let scaled = max_world_distance * local_speed;
        if !scaled.is_finite() || scaled <= 0.0 {
            return None;
        }
        scaled
    } else {
        f32::INFINITY
    };

    let eps_y = ((height_range.1 - height_range.0) * 1e-3).max(0.05);
    let aabb_min = Vec3::new(0.0, height_range.0 - eps_y, 0.0);
    let aabb_max = Vec3::new(
        grid_size.x as f32 * tile_world_size,
        height_range.1 + eps_y,
        grid_size.y as f32 * tile_world_size,
    );
    let (t_enter, t_exit) = intersect_ray_aabb(origin_local, dir_local, aabb_min, aabb_max, max_local_distance)?;
    let walk_dist = t_exit - t_enter;
    if !walk_dist.is_finite() || walk_dist <= 0.0 {
        return None;
    }

    let vertex_spacing = tile_world_size / (resolution - 1) as f32;
    let base_step = (vertex_spacing * 0.5).max(0.05);
    let step_size = base_step.min((walk_dist * 0.5).max(1e-4));
    let walk_origin = origin_local + dir_local * t_enter;
    let walk_limit = walk_dist + step_size;

    let local_hit = raycast_terrain(
        grid_size,
        tile_world_size,
        height_range,
        walk_origin,
        dir_local,
        walk_limit,
        step_size,
        tile_lookup,
    )?;

    let hit_local_t = t_enter + local_hit.distance;
    if hit_local_t > max_local_distance + 1e-5 {
        return None;
    }
    let world_distance = hit_local_t / local_speed;
    if !world_distance.is_finite() || world_distance > max_world_distance + 1e-5 {
        return None;
    }

    let hit_node_pos = Vec3::new(
        local_hit.position.x + world_origin_xz.x,
        local_hit.position.y,
        local_hit.position.z + world_origin_xz.y,
    );
    let world_position = world_matrix.transform_point3(hit_node_pos);
    let normal_matrix = Mat3::from_mat4(inv_world).transpose();
    let transformed_normal = (normal_matrix * local_hit.normal).normalize_or_zero();
    let world_normal = if transformed_normal.is_finite() && transformed_normal.length_squared() > 1e-6 {
        transformed_normal
    } else {
        Vec3::Y
    };
    if !world_position.is_finite() {
        return None;
    }

    Some(TerrainWorldRaycastHit {
        position: world_position,
        normal: world_normal,
        distance: world_distance,
        height: world_position.y,
    })
}

fn intersect_ray_aabb(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3, max_t: f32) -> Option<(f32, f32)> {
    let mut t_min = 0.0_f32;
    let mut t_max = max_t;
    for axis in 0..3 {
        let o = origin[axis];
        let d = dir[axis];
        let lo = min[axis];
        let hi = max[axis];
        if d.abs() <= 1e-8 {
            if o < lo || o > hi {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t0 = (lo - o) * inv;
            let mut t1 = (hi - o) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            t_min = t_min.max(t0);
            t_max = t_max.min(t1);
            if t_max < t_min {
                return None;
            }
        }
    }
    if t_max < 0.0 || !t_min.is_finite() || !t_max.is_finite() {
        return None;
    }
    Some((t_min.max(0.0), t_max))
}

fn mat4_is_finite(matrix: Mat4) -> bool {
    matrix.x_axis.is_finite() && matrix.y_axis.is_finite() && matrix.z_axis.is_finite() && matrix.w_axis.is_finite()
}
