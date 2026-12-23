use acacia_ecs::World;
use acacia_physics2d::{Collider2D, ColliderShape2D, Joint2D, JointKind2D, Rigidbody2D};
use acacia_scripting_ffi::ffi::component_probe::{managed_component_exists, managed_component_first};

const RIGIDBODY_2D_KIND: u32 = 35;
const COLLIDER_2D_KIND: u32 = 43;
const JOINT_2D_KIND: u32 = 48;
const COMPONENT_CATEGORY: u32 = 0;

#[test]
fn registered_probe_exposes_2d_physics_components() {
    crate::register();
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<Joint2D>("Joint2D");

    let body = world.spawn();
    world.add_component(body, Rigidbody2D::default());

    let capsule = world.spawn();
    world.add_component(
        capsule,
        Collider2D::default().with_shape(ColliderShape2D::Capsule {
            half_height: 1.0,
            radius: 0.5,
        }),
    );

    let spring = world.spawn();
    world.add_component(
        spring,
        Joint2D::default()
            .with_body_a(body)
            .with_body_b(capsule)
            .with_kind(JointKind2D::Spring {
                rest_length: 1.0,
                stiffness: 10.0,
                damping: 1.0,
            }),
    );

    assert_eq!(managed_component_exists(&world, body, RIGIDBODY_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, body, COLLIDER_2D_KIND), Some(false));
    assert_eq!(managed_component_exists(&world, capsule, COLLIDER_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, spring, JOINT_2D_KIND), Some(true));
    assert_eq!(managed_component_exists(&world, capsule, JOINT_2D_KIND), Some(false));
    assert_eq!(
        managed_component_first(&world, capsule, COMPONENT_CATEGORY),
        Some(COLLIDER_2D_KIND)
    );
    assert_eq!(
        managed_component_first(&world, spring, COMPONENT_CATEGORY),
        Some(JOINT_2D_KIND)
    );
}
