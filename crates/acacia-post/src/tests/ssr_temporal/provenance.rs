use super::*;
use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::WorldTransform3D;
use acacia_render::{CurrentRenderView, RenderViewSpace};
use acacia_render3d::{Camera3D, current_render_view_from_camera_3d};
use glam::{Quat, Vec2};

fn fixture() -> (World, acacia_core::Entity, CurrentRenderView) {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let entity = world.spawn();
    let camera = Camera3D::default();
    let pose = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(1_000_000.0, -4.0, 9.0))
        .with_local_rotation(Quat::from_rotation_y(0.37).to_script())
        .to_world();
    let mut actual = current_render_view_from_camera_3d(entity, &camera, &pose, None);
    actual.entity = None;
    actual.jitter = Vec2::new(0.0013, -0.0021);
    actual.view_projection = actual.jitter_projection(actual.unjittered_view_projection);
    world.add_component(entity, camera);
    world.add_component(entity, pose);
    (world, entity, actual)
}

#[test]
fn canonical_prepared_pose_admits_jitter_without_associativity_comparison() {
    let (world, entity, actual) = fixture();
    assert_eq!(actual.space, RenderViewSpace::World3D);
    let admitted = SsrCamera::of(&world, &actual).expect("same canonical pose is admissible");
    let camera = world.get_component::<Camera3D>(entity).unwrap();
    let pose = world.get_component::<WorldTransform3D>(entity).unwrap();
    assert_eq!(
        admitted.proj,
        actual.jitter_projection(camera.projection_matrix().to_glam())
    );
    assert_eq!(admitted.view, camera.view_matrix(&pose).to_glam());
    assert!(admitted.inv_proj.is_finite() && admitted.inv_view.is_finite());
}

#[test]
fn entityless_output_rejects_different_missing_and_invalid_canonical_pose() {
    let (mut world, entity, actual) = fixture();
    let original = *world.get_component::<WorldTransform3D>(entity).unwrap();
    // A magnitude-scaled matrix epsilon could admit this representable metre
    // at a large world translation. Identical canonical construction cannot.
    *world.get_component_mut::<WorldTransform3D>(entity).unwrap() = acacia_ecs::engine::world_transform_3d(
        original.position().to_glam() + Vec3::X,
        original.rotation().to_glam(),
        original.scale().to_glam(),
    );
    assert!(SsrCamera::of(&world, &actual).is_none());
    *world.get_component_mut::<WorldTransform3D>(entity).unwrap() = original;
    assert!(world.set_component_enabled::<Camera3D>(entity, false));
    assert!(SsrCamera::of(&world, &actual).is_none());
    assert!(world.set_component_enabled::<Camera3D>(entity, true));
    let mut invalid = actual;
    invalid.view_projection.x_axis.x = f32::NAN;
    assert!(SsrCamera::of(&world, &invalid).is_none());
    invalid.view_projection = Mat4::ZERO;
    invalid.unjittered_view_projection = Mat4::ZERO;
    assert!(SsrCamera::of(&world, &invalid).is_none());
}
