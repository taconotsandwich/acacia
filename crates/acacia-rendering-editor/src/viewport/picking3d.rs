macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_ecs::WorldTransform3D;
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
#[doc(hidden)]
$test_visibility fn camera_ray_through_pixel(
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

/// Intersect a world-space ray with a world-space UI canvas in 3D. The canvas
/// lives in local XY, centered at the transform origin, facing local +Z. Hits
/// are double-sided so authoring selection works from either side.
#[doc(hidden)]
$test_visibility fn ray_canvas3d_world(
    origin: Vec3,
    dir: Vec3,
    transform: &WorldTransform3D,
    world_size: [f32; 2],
) -> Option<f32> {
    let half = Vec2::new(world_size[0], world_size[1]) * 0.5;
    if half.x <= f32::EPSILON || half.y <= f32::EPSILON {
        return None;
    }
    if transform.scale().x.abs() <= f32::EPSILON || transform.scale().y.abs() <= f32::EPSILON {
        return None;
    }

    let normal = transform.rotation() * Vec3::Z;
    let denom = normal.dot(dir);
    if denom.abs() <= 1.0e-6 {
        return None;
    }
    let t = (transform.position() - origin).dot(normal) / denom;
    if !t.is_finite() || t < 0.0 {
        return None;
    }

    let point = origin + dir * t;
    let local_scaled = transform.rotation().inverse() * (point - transform.position());
    let local = Vec2::new(
        local_scaled.x / transform.scale().x,
        local_scaled.y / transform.scale().y,
    );
    if (-half.x..=half.x).contains(&local.x) && (-half.y..=half.y).contains(&local.y) {
        Some(t)
    } else {
        None
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
