use acacia_ecs::GlobalTransform3D;
use glam::{Mat4, Vec2, Vec3};

/// World-space ray (origin, normalized direction) through viewport pixel
/// `(x, y)` of a camera drawing with `view_proj`. Screen y grows downward, so
/// it is flipped into +Y-up NDC. The ray starts on the near plane, which an
/// orthographic camera needs: its rays share a direction, not an origin.
/// Direction is `Vec3::ZERO` only in the degenerate case where unprojection
/// collapses (caller treats it as a miss).
///
/// Split out from the renderer so the unproject sign conventions can be
/// unit-tested without building a GPU app.
pub(super) fn camera_ray_through_pixel(
    view_proj: Mat4,
    width: f32,
    height: f32,
    x: f32,
    y: f32,
) -> (Vec3, Vec3) {
    let ndc_x = (x / width) * 2.0 - 1.0;
    let ndc_y = 1.0 - (y / height) * 2.0;
    let inv = view_proj.inverse();
    let near_point = inv.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
    let far_point = inv.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
    (near_point, (far_point - near_point).normalize_or_zero())
}

/// Intersect a world-space ray with an entity's local-space mesh AABB after
/// transforming it to world space. The 8 local corners are transformed and their
/// world min/max taken, giving a (loose under rotation) enclosing box — tight
/// enough for click picking. Returns the entry distance along the ray.
pub(super) fn ray_aabb_world(
    origin: Vec3,
    dir: Vec3,
    local_min: [f32; 3],
    local_max: [f32; 3],
    transform: &GlobalTransform3D,
) -> Option<f32> {
    let lmin = Vec3::from(local_min);
    let lmax = Vec3::from(local_max);
    let mut wmin = Vec3::splat(f32::INFINITY);
    let mut wmax = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8u8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lmin.x } else { lmax.x },
            if i & 2 == 0 { lmin.y } else { lmax.y },
            if i & 4 == 0 { lmin.z } else { lmax.z },
        );
        let world = transform.position + transform.rotation * (corner * transform.scale);
        wmin = wmin.min(world);
        wmax = wmax.max(world);
    }
    ray_aabb(origin, dir, wmin, wmax)
}

/// Slab-method ray vs axis-aligned box. Returns the nearest non-negative entry
/// distance, or `None` if the ray misses or the box lies entirely behind it.
pub(super) fn ray_aabb(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    // 1/0 -> infinity is intentional: a zero-component direction never enters
    // that slab, and the min/max below collapse it to a clean miss/hit.
    let inv = Vec3::new(
        if dir.x != 0.0 {
            1.0 / dir.x
        } else {
            f32::INFINITY
        },
        if dir.y != 0.0 {
            1.0 / dir.y
        } else {
            f32::INFINITY
        },
        if dir.z != 0.0 {
            1.0 / dir.z
        } else {
            f32::INFINITY
        },
    );
    let t1 = (min - origin) * inv;
    let t2 = (max - origin) * inv;
    let tmin = t1.min(t2);
    let tmax = t1.max(t2);
    let entry = tmin.x.max(tmin.y).max(tmin.z);
    let exit = tmax.x.min(tmax.y).min(tmax.z);
    if exit < 0.0 || entry > exit {
        None
    } else {
        Some(entry.max(0.0))
    }
}

/// The nearest painted cell of any active `Tilemap3D` along a world-space ray
/// with a unit direction, as (distance, tilemap entity). The distance is in
/// world units, like the mesh and canvas hits it is compared with.
#[cfg(feature = "editor-package-acacia-tilemap3d")]
pub(super) fn nearest_tilemap3d_hit(
    world: &acacia_ecs::World,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, acacia_core::Entity)> {
    use acacia_tilemap::tilemap3d::Tilemap3D;

    let mut nearest: Option<(f32, acacia_core::Entity)> = None;
    world.for_each_instance::<Tilemap3D>(acacia_ecs::Active, |entity, tilemap| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        if let Some(hit) = tilemap.raycast(origin, dir, f32::INFINITY, &transform) {
            if nearest.is_none_or(|(best, _)| hit.distance < best) {
                nearest = Some((hit.distance, entity));
            }
        }
    });
    nearest
}

/// Intersect a world-space ray with a world-space UI canvas in 3D. The canvas
/// lives in local XY, centered at the transform origin, facing local +Z. Hits
/// are double-sided so authoring selection works from either side.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn ray_canvas3d_world(
    origin: Vec3,
    dir: Vec3,
    transform: &GlobalTransform3D,
    world_size: [f32; 2],
) -> Option<f32> {
    let half = Vec2::new(world_size[0], world_size[1]) * 0.5;
    if half.x <= f32::EPSILON || half.y <= f32::EPSILON {
        return None;
    }
    if transform.scale.x.abs() <= f32::EPSILON || transform.scale.y.abs() <= f32::EPSILON {
        return None;
    }

    let normal = transform.rotation * Vec3::Z;
    let denom = normal.dot(dir);
    if denom.abs() <= 1.0e-6 {
        return None;
    }
    let t = (transform.position - origin).dot(normal) / denom;
    if !t.is_finite() || t < 0.0 {
        return None;
    }

    let point = origin + dir * t;
    let local_scaled = transform.rotation.inverse() * (point - transform.position);
    let local = Vec2::new(
        local_scaled.x / transform.scale.x,
        local_scaled.y / transform.scale.y,
    );
    if (-half.x..=half.x).contains(&local.x) && (-half.y..=half.y).contains(&local.y) {
        Some(t)
    } else {
        None
    }
}
