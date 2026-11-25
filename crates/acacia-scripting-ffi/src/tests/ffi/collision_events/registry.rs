use crate::ffi::collision_events::dispatch::{
    CollisionDispatchHooks, dispatch_collision_events_3d, register_collision_dispatch,
};

#[test]
fn collision_dispatch_calls_registered_package_callbacks() {
    struct Package;
    struct Calls(u32);
    impl acacia_ecs::Resource for Calls {}

    register_collision_dispatch::<Package>(CollisionDispatchHooks {
        collision_3d: Some(|world| {
            if let Some(calls) = world.get_resource_mut::<Calls>() {
                calls.0 += 1;
            }
        }),
        ..Default::default()
    });
    let mut world = acacia_ecs::World::new();
    world.insert_resource(Calls(0));

    dispatch_collision_events_3d(&mut world);

    assert_eq!(world.resource::<Calls>().0, 1);
}
