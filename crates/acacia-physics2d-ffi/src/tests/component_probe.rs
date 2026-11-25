use acacia_ecs::World;
use acacia_scripting_ffi::ffi::component_probe::{
    managed_component_exists, managed_component_first,
};

const COLLIDER_2D_CATEGORY: u32 = 1;
const RIGIDBODY_2D_KIND: u32 = 35;
const CIRCLE_COLLIDER_2D_KIND: u32 = 43;

#[test]
fn registered_probe_exposes_2d_physics_components_and_categories() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_physics2d::Rigidbody2D>("Rigidbody2D");
    world.register_component::<acacia_physics2d::Collider2D>("Collider2D");

    let body = world.spawn();
    world.add_component(body, acacia_physics2d::Rigidbody2D::default());

    let collider = world.spawn();
    world.add_component(collider, acacia_physics2d::Collider2D::circle(1.0));

    assert_eq!(
        managed_component_exists(&world, body, RIGIDBODY_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, collider, CIRCLE_COLLIDER_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_first(&world, collider, COLLIDER_2D_CATEGORY),
        Some(CIRCLE_COLLIDER_2D_KIND)
    );
}
