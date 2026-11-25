use acacia_ecs::World;
use acacia_scripting_ffi::ffi::component_probe::{
    managed_component_exists, managed_component_first,
};

const BOX_COLLIDER_3D_KIND: u32 = 3;
const SPHERE_COLLIDER_3D_KIND: u32 = 4;
const RIGIDBODY_3D_KIND: u32 = 19;
const COLLIDER_3D_CATEGORY: u32 = 2;

#[test]
fn registered_probe_exposes_3d_physics_components_and_categories() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
    world.register_component::<acacia_physics3d::Collider3D>("Collider3D");

    let body = world.spawn();
    world.add_component(body, acacia_physics3d::Rigidbody3D::default());

    let collider = world.spawn();
    world.add_component(collider, acacia_physics3d::Collider3D::sphere(1.0));

    assert_eq!(
        managed_component_exists(&world, body, RIGIDBODY_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, collider, SPHERE_COLLIDER_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, collider, BOX_COLLIDER_3D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_first(&world, collider, COLLIDER_3D_CATEGORY),
        Some(SPHERE_COLLIDER_3D_KIND)
    );
}
