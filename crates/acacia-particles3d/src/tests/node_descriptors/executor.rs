use crate::components::{node_pose_3d, register_gpu_executor};
use crate::view::camera_mask;
use acacia_ecs::GlobalTransform3D;
use acacia_render3d::Camera3D;
use glam::{Quat, Vec3};

#[test]
fn node_pose_3d_reads_transform_or_defaults_to_origin() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let plain = world.spawn();
    let transformed = world.spawn();
    let rotation = Quat::from_rotation_y(0.7);
    world.add_component(
        transformed,
        GlobalTransform3D {
            position: Vec3::new(1.0, 2.0, -3.0),
            rotation,
            scale: Vec3::ONE,
        },
    );

    assert_eq!(node_pose_3d(&world, plain), (Vec3::ZERO, Quat::IDENTITY));
    assert_eq!(node_pose_3d(&world, transformed), (Vec3::new(1.0, 2.0, -3.0), rotation));
}

#[test]
fn camera_mask_3d_uses_highest_priority_camera_or_all_bits() {
    let mut world = acacia_ecs::world::World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    assert_eq!(camera_mask(&world), u32::MAX);

    let low = world.spawn();
    let cam_low = Camera3D {
        priority: 0,
        culling_mask: 1 << 1,
        ..Default::default()
    };
    world.add_component(low, cam_low);
    world.add_component(low, GlobalTransform3D::default());

    let high = world.spawn();
    let cam_high = Camera3D {
        priority: 10,
        culling_mask: 1 << 5,
        ..Default::default()
    };
    world.add_component(high, cam_high);
    world.add_component(high, GlobalTransform3D::default());

    assert_eq!(camera_mask(&world), 1 << 5);
}

#[test]
fn register_gpu_executor_registers_3d_cpu_and_gpu_systems() {
    use acacia_vfx::unstable::component_kit::is_gpu_particle_system_registered;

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
