use crate::components::{node_pose_3d, register_gpu_executor};
use crate::view::camera_mask;
use acacia_app::RenderLayerMask;
use acacia_core::engine::ToGlam;
use acacia_core::{Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_render3d::Camera3D;

#[test]
fn node_pose_3d_reads_transform_or_defaults_to_origin() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let plain = world.spawn();
    let transformed = world.spawn();
    let rotation = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.7);
    world.add_component(
        transformed,
        acacia_ecs::engine::world_transform_3d(
            Vector3::new(1.0, 2.0, -3.0).to_glam(),
            rotation.to_glam(),
            Vector3::ONE.to_glam(),
        ),
    );

    assert_eq!(node_pose_3d(&world, plain), (Vector3::ZERO, Quaternion::IDENTITY));
    assert_eq!(
        node_pose_3d(&world, transformed),
        (Vector3::new(1.0, 2.0, -3.0), rotation)
    );
}

#[test]
fn camera_mask_3d_uses_highest_priority_camera_or_all_bits() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");

    assert_eq!(camera_mask(&world), u32::MAX);

    let low = world.spawn();
    let cam_low = Camera3D::default()
        .with_priority(0)
        .with_culling_mask(RenderLayerMask::new(1 << 1));
    world.add_component(low, cam_low);
    world.add_component(low, WorldTransform3D::default());

    let high = world.spawn();
    let cam_high = Camera3D::default()
        .with_priority(10)
        .with_culling_mask(RenderLayerMask::new(1 << 5));
    world.add_component(high, cam_high);
    world.add_component(high, WorldTransform3D::default());

    assert_eq!(camera_mask(&world), 1 << 5);
}

#[test]
fn register_gpu_executor_registers_3d_cpu_and_gpu_systems() {
    use acacia_vfx::engine::component_kit::is_gpu_particle_system_registered;

    let mut world = acacia_ecs::world::World::new();
    assert!(!is_gpu_particle_system_registered::<
        crate::CpuParticleSystem3D,
        crate::GpuParticleSystem3D,
    >(&world));
    register_gpu_executor(&mut world);
    assert!(is_gpu_particle_system_registered::<
        crate::CpuParticleSystem3D,
        crate::GpuParticleSystem3D,
    >(&world));
}
