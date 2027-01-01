use acacia_core::engine::ToGlam;
macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_ecs::WorldTransform3D;
use glam::{Vec2, Vec3};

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

    let normal = transform.rotation().to_glam() * Vec3::Z;
    let denom = normal.dot(dir);
    if denom.abs() <= 1.0e-6 {
        return None;
    }
    let t = (transform.position().to_glam() - origin).dot(normal) / denom;
    if !t.is_finite() || t < 0.0 {
        return None;
    }

    let point = origin + dir * t;
    let local_scaled = transform.rotation().to_glam().inverse() * (point - transform.position().to_glam());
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
