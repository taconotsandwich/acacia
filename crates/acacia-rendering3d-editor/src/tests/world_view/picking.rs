use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_gizmos::GizmoCameraView;
use acacia_rendering_editor::viewport::camera::perspective_pose;
use glam::{Vec2, Vec3};

use super::{mesh_triangles, ray_aabb_world};
use crate::world_view::camera::{camera_of, view_projection};

fn at(position: Vec3) -> WorldTransform3D {
    acacia_ecs::Transform3D::identity()
        .with_local_position(position.to_script())
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::ONE)
        .to_world()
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
    let (eye, projection, lens) = camera_of(perspective_pose(at(Vec3::new(0.0, 0.0, -5.0)), 1.0));
    let view_proj = view_projection(&eye, projection, lens);
    let camera = GizmoCameraView::from_view_proj(
        eye.position().to_glam(),
        Vec3::Z,
        Vec3::Y,
        view_proj,
        Vec2::new(256.0, 256.0),
        lens.field_of_view,
    );
    let (origin, dir) = camera.screen_ray(Vec2::new(128.0, 128.0));
    assert!(
        (origin - Vec3::new(0.0, 0.0, -4.9)).length() < 1e-4,
        "the ray should start on the near plane ahead of the eye, starts at {origin:?}"
    );
    assert!(dir.z > 0.99, "center ray should point along +Z, got {dir:?}");
    assert!(ray_aabb_world(origin, dir, Vec3::splat(-0.5), Vec3::splat(0.5), &at(Vec3::ZERO)).is_some());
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

#[test]
fn nearest_mesh_skips_shadows_only_renderers() {
    use std::sync::Arc;

    use acacia_core::{AssetId, ShadowCastingMode};
    use acacia_ecs::World;
    use acacia_loader::Handle;
    use acacia_mesh::primitives::cube_mesh;
    use acacia_render3d::{MaterialId, MeshFilter, MeshRenderer};

    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<MeshRenderer>("MeshRenderer");

    let handle = Handle::from_loaded(AssetId::new(), Arc::new(cube_mesh()));
    let grid = world.spawn();
    let shadows_only = world.spawn();
    world.add_component(shadows_only, at(Vec3::new(0.0, 0.0, 0.0)));
    world.add_component(
        shadows_only,
        acacia_render3d::engine::mesh_filter_from_handle(handle.clone()),
    );
    world.add_component(
        shadows_only,
        MeshRenderer::default()
            .with_material(MaterialId(AssetId::new()).into())
            .with_shadow_casting_mode(ShadowCastingMode::ShadowsOnly),
    );

    let visible = world.spawn();
    world.add_component(visible, at(Vec3::new(0.0, 0.0, 2.0)));
    world.add_component(visible, acacia_render3d::engine::mesh_filter_from_handle(handle));
    world.add_component(
        visible,
        MeshRenderer::default()
            .with_material(MaterialId(AssetId::new()).into())
            .with_shadow_casting_mode(ShadowCastingMode::On),
    );

    let overlays = super::EditorOverlays3D { grid };
    let picked = super::nearest_mesh(&world, &overlays, Vec3::new(0.0, 0.0, -5.0), Vec3::Z);
    assert_eq!(picked.map(|(_, entity)| entity), Some(visible));
}
