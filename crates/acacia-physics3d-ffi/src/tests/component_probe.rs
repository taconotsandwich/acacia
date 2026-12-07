use acacia_ecs::World;
use acacia_scripting_ffi::ffi::component_probe::{managed_component_exists, managed_component_first};

const BOX_COLLIDER_3D_KIND: u32 = 3;
const SPHERE_COLLIDER_3D_KIND: u32 = 4;
const CAPSULE_COLLIDER_3D_KIND: u32 = 5;
const RIGIDBODY_3D_KIND: u32 = 19;
const SPRING_JOINT_3D_KIND: u32 = 26;
const COLLIDER_3D_CATEGORY: u32 = 2;

#[test]
fn registered_probe_exposes_3d_physics_components_and_categories() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
    world.register_component::<acacia_physics3d::Collider3D>("Collider3D");
    world.register_component::<acacia_physics3d::Joint3D>("Joint3D");

    let body = world.spawn();
    world.add_component(body, acacia_physics3d::Rigidbody3D::default());

    let collider = world.spawn();
    world.add_component(collider, acacia_physics3d::Collider3D::sphere(1.0));

    let capsule = world.spawn();
    world.add_component(
        capsule,
        acacia_physics3d::Collider3D::Capsule {
            half_height: 1.0,
            radius: 0.5,
        },
    );

    let spring = world.spawn();
    world.add_component(
        spring,
        acacia_physics3d::Joint3D {
            body_a: body,
            body_b: capsule,
            joint_type: acacia_physics3d::JointType3D::Spring {
                rest_length: 1.0,
                stiffness: 10.0,
                damping: 1.0,
            },
            anchor_a: glam::Vec3::ZERO,
            anchor_b: glam::Vec3::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );

    assert_eq!(managed_component_exists(&world, body, RIGIDBODY_3D_KIND), Some(true));
    assert_eq!(
        managed_component_exists(&world, collider, SPHERE_COLLIDER_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, collider, BOX_COLLIDER_3D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_exists(&world, capsule, CAPSULE_COLLIDER_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, spring, SPRING_JOINT_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_first(&world, collider, COLLIDER_3D_CATEGORY),
        Some(SPHERE_COLLIDER_3D_KIND)
    );
}
