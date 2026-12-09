use super::*;
use acacia_ecs::GlobalTransform2D;
use acacia_render2d::Camera2D;
use glam::{Quat, Vec2, Vec3};

#[test]
fn node_pose_2d_reads_transform_or_defaults_to_origin() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    let plain = world.spawn();
    let transformed = world.spawn();
    let angle = 0.6f32;
    world.add_component(
        transformed,
        GlobalTransform2D {
            position: Vec2::new(3.0, -4.0),
            rotation: angle,
            scale: Vec2::ONE,
        },
    );

    assert_eq!(node_pose_2d(&world, plain), (Vec3::ZERO, Quat::IDENTITY));
    assert_eq!(
        node_pose_2d(&world, transformed),
        (Vec3::new(3.0, -4.0, 0.0), Quat::from_rotation_z(angle))
    );
}

#[test]
fn camera_mask_2d_unions_active_cameras_or_returns_all_bits() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");

    assert_eq!(camera_mask_2d(&world), u32::MAX);

    let first = world.spawn();
    let cam_a = Camera2D {
        culling_mask: 1 << 1,
        ..Default::default()
    };
    world.add_component(first, cam_a);
    world.add_component(first, GlobalTransform2D::default());

    let second = world.spawn();
    let cam_b = Camera2D {
        culling_mask: 1 << 4,
        ..Default::default()
    };
    world.add_component(second, cam_b);
    world.add_component(second, GlobalTransform2D::default());

    let third = world.spawn();
    let cam_c = Camera2D {
        culling_mask: (1 << 1) | (1 << 2),
        ..Default::default()
    };
    world.add_component(third, cam_c);
    world.add_component(third, GlobalTransform2D::default());

    assert_eq!(camera_mask_2d(&world), (1 << 1) | (1 << 2) | (1 << 4));
}

#[test]
fn register_gpu_executor_registers_2d_cpu_and_gpu_systems() {
    use acacia_vfx::unstable::component_kit::is_gpu_particle_system_registered;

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
