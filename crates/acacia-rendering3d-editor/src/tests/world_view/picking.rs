use acacia_ecs::WorldTransform3D;
use acacia_rendering_editor::viewport::camera::perspective_pose;
use acacia_rendering_editor::viewport::picking3d::camera_ray_through_pixel;
use glam::{Quat, Vec3};

use super::{mesh_triangles, ray_aabb, ray_aabb_world};
use crate::world_view::camera::{camera_of, view_projection};

fn at(position: Vec3) -> WorldTransform3D {
    acacia_ecs::Transform3D::identity()
        .with_local_position(position)
        .with_local_rotation(Quat::IDENTITY)
        .with_local_scale(Vec3::ONE)
        .to_world()
}

#[test]
fn ray_aabb_hits_box_ahead_and_misses_to_the_side() {
    // From -Z aimed along +Z, a unit box at the origin is entered at t ~= 4.
    let hit = ray_aabb(Vec3::new(0.0, 0.0, -5.0), Vec3::Z, Vec3::splat(-1.0), Vec3::splat(1.0));
    assert!((hit.expect("ray should hit") - 4.0).abs() < 1e-4);

    // Same origin aimed along +X never enters the box.
    assert!(ray_aabb(Vec3::new(0.0, 0.0, -5.0), Vec3::X, Vec3::splat(-1.0), Vec3::splat(1.0),).is_none());
}

#[test]
fn ray_aabb_world_tracks_the_entity_transform() {
    let (min, max) = (Vec3::splat(-0.5), Vec3::splat(0.5));
    let origin = Vec3::new(0.0, 0.0, -5.0);
    let dir = Vec3::Z;
    assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::ZERO)).is_some());
    // Translated far aside, the same ray misses it.
    assert!(ray_aabb_world(origin, dir, min, max, &at(Vec3::new(100.0, 0.0, 0.0))).is_none());
}

#[test]
fn camera_ray_center_aims_along_the_view_and_hits_a_centered_cube() {
    // Local +Z is the forward direction (matching `Camera3D::view_matrix`
    // and `Transform3D.Forward`), so an identity-rotation camera at (0,0,-5)
    // looks along +Z toward a cube at the origin.
    let (eye, projection) = camera_of(perspective_pose(at(Vec3::new(0.0, 0.0, -5.0)), 1.0));
    let view_proj = view_projection(&eye, projection);
    let (origin, dir) = camera_ray_through_pixel(view_proj, 256.0, 256.0, 128.0, 128.0);
    assert!(
        (origin - Vec3::new(0.0, 0.0, -4.9)).length() < 1e-4,
        "the ray should start on the near plane ahead of the eye, starts at {origin:?}"
    );
    assert!(dir.z > 0.99, "center ray should point along +Z, got {dir:?}");
    assert!(ray_aabb_world(origin, dir, Vec3::splat(-0.5), Vec3::splat(0.5), &at(Vec3::ZERO)).is_some());
}

#[test]
fn camera_ray_top_pixel_tilts_upward() {
    let (eye, projection) = camera_of(perspective_pose(at(Vec3::new(0.0, 0.0, -5.0)), 1.0));
    let view_proj = view_projection(&eye, projection);
    let (_, dir) = camera_ray_through_pixel(view_proj, 256.0, 256.0, 128.0, 10.0);
    assert!(dir.y > 0.0, "top-of-screen ray should tilt upward, got {dir:?}");
}

#[test]
fn mesh_triangles_follow_indices_and_skip_missing_corners() {
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let triangles = mesh_triangles(&positions, &[0, 1, 2, 3, 2, 1, 0, 9, 1]);
    assert_eq!(
        triangles,
        vec![[Vec3::ZERO, Vec3::X, Vec3::Y], [Vec3::Z, Vec3::Y, Vec3::X]]
    );
    assert_eq!(
        mesh_triangles(&positions[..3], &[]),
        vec![[Vec3::ZERO, Vec3::X, Vec3::Y]]
    );
}
