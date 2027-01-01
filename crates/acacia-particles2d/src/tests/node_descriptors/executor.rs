use super::*;
use acacia_app::RenderLayerMask;
use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, Vector2, Vector3};
use acacia_ecs::WorldTransform2D;
use acacia_render2d::Camera2D;

#[test]
fn node_pose_2d_reads_transform_or_defaults_to_origin() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let plain = world.spawn();
    let transformed = world.spawn();
    let angle = 0.6f32;
    world.add_component(
        transformed,
        acacia_ecs::engine::world_transform_2d(Vector2::new(3.0, -4.0).to_glam(), angle, Vector2::ONE.to_glam()),
    );

    assert_eq!(node_pose_2d(&world, plain), (Vector3::ZERO, Quaternion::IDENTITY));
    assert_eq!(
        node_pose_2d(&world, transformed),
        (
            Vector3::new(3.0, -4.0, 0.0),
            Quaternion::create_from_axis_angle(Vector3::UNIT_Z, angle)
        )
    );
}

#[test]
fn camera_mask_2d_unions_active_cameras_or_returns_all_bits() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");

    assert_eq!(camera_mask_2d(&world), u32::MAX);

    let first = world.spawn();
    let cam_a = Camera2D::default().with_culling_mask(RenderLayerMask::new(1 << 1));
    world.add_component(first, cam_a);
    world.add_component(first, WorldTransform2D::default());

    let second = world.spawn();
    let cam_b = Camera2D::default().with_culling_mask(RenderLayerMask::new(1 << 4));
    world.add_component(second, cam_b);
    world.add_component(second, WorldTransform2D::default());

    let third = world.spawn();
    let cam_c = Camera2D::default().with_culling_mask(RenderLayerMask::new((1 << 1) | (1 << 2)));
    world.add_component(third, cam_c);
    world.add_component(third, WorldTransform2D::default());

    assert_eq!(camera_mask_2d(&world), (1 << 1) | (1 << 2) | (1 << 4));
}

#[test]
fn register_gpu_executor_registers_2d_cpu_and_gpu_systems() {
    use acacia_vfx::engine::component_kit::is_gpu_particle_system_registered;

    let mut world = acacia_ecs::world::World::new();
    assert!(!is_gpu_particle_system_registered::<
        crate::CpuParticleSystem2D,
        crate::GpuParticleSystem2D,
    >(&world));
    register_gpu_executor(&mut world);
    assert!(is_gpu_particle_system_registered::<
        crate::CpuParticleSystem2D,
        crate::GpuParticleSystem2D,
    >(&world));
}
