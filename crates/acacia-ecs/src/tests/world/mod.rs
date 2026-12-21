use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

impl crate::component::Component for Position {
    const CLONE: crate::component::ComponentClone<Self> = crate::component::ComponentClone::copy();

    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, crate::Component)]
struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, crate::Component)]
struct Health {
    hp: u32,
}

fn world_with_components() -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    world
}

mod component_view;
mod deferred_hooks;
mod dynamic;
mod entity;
mod epoch;
mod instances;
mod lifecycle;
mod observers;
mod removal;
mod requirements;
mod reserve;
#[cfg(feature = "std")]
mod resource_scope;
mod transform_motion;
