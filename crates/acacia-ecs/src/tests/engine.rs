use crate::World;
use crate::engine::WorldPlacedComponents;

#[derive(Clone, Copy)]
struct Socket;
crate::impl_component!(Socket);

#[derive(Clone, Copy)]
struct Rider;
crate::impl_component!(Rider);

#[derive(Clone, Copy)]
struct Prop;
crate::impl_component!(Prop);

/// Only a node with a registered component is placed by that component's
/// system, however often and in whatever order the types are registered.
#[test]
fn registered_components_place_the_nodes_that_have_them() {
    let mut world = World::new();
    world.register_component::<Socket>("Socket");
    world.register_component::<Rider>("Rider");
    world.register_component::<Prop>("Prop");
    let [socket, rider, prop, bare] = core::array::from_fn(|_| world.spawn());
    world.add_component(socket, Socket);
    world.add_component(rider, Rider);
    world.add_component(prop, Prop);

    WorldPlacedComponents::register::<Socket>(&mut world);
    WorldPlacedComponents::register::<Rider>(&mut world);
    WorldPlacedComponents::register::<Socket>(&mut world);

    let placed = world.resource::<WorldPlacedComponents>();
    assert_eq!(
        [socket, rider, prop, bare].map(|node| placed.place(&world, node)),
        [true, true, false, false]
    );
}
