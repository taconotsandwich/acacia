use acacia_ecs::World;
use acacia_physics3d::{Collider3D, ColliderShape3D, Joint3D, JointKind3D, Rigidbody3D};
use acacia_scripting_ffi::ffi::component_probe::{managed_component_exists, managed_component_first};

const COLLIDER_3D_KIND: u32 = 3;
const RIGIDBODY_3D_KIND: u32 = 19;
const JOINT_3D_KIND: u32 = 21;
const COMPONENT_CATEGORY: u32 = 0;

#[test]
fn registered_probe_exposes_3d_physics_components() {
    crate::register();
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<Joint3D>("Joint3D");

    let body = world.spawn();
    world.add_component(body, Rigidbody3D::default());

    let capsule = world.spawn();
    world.add_component(
        capsule,
        Collider3D::default().with_shape(ColliderShape3D::Capsule {
            half_height: 1.0,
            radius: 0.5,
        }),
    );

    let spring = world.spawn();
    world.add_component(
        spring,
        Joint3D::default()
            .with_body_a(body)
            .with_body_b(capsule)
            .with_kind(JointKind3D::Spring {
                rest_length: 1.0,
                stiffness: 10.0,
                damping: 1.0,
            }),
    );

    assert_eq!(managed_component_exists(&world, body, RIGIDBODY_3D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, body, COLLIDER_3D_KIND), Some(false));
    assert_eq!(managed_component_exists(&world, capsule, COLLIDER_3D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, spring, JOINT_3D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, capsule, JOINT_3D_KIND), Some(false));
    assert_eq!(
        managed_component_first(&world, capsule, COMPONENT_CATEGORY),
        Some(COLLIDER_3D_KIND)
    );
}
