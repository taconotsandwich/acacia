use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

impl crate::component::Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Health {
    hp: u32,
}

fn world_with_components() -> World {
    let mut world = World::new();
    world.register_clonable_component::<Position>("Position");
    world.register_clonable_component::<Velocity>("Velocity");
    world.register_clonable_component::<Health>("Health");
    world
}

#[path = "tests/deferred_hooks.rs"]
mod deferred_hooks;
#[path = "tests/dynamic.rs"]
mod dynamic;
#[path = "tests/entity.rs"]
mod entity;
#[path = "tests/epoch.rs"]
mod epoch;
#[path = "tests/instances.rs"]
mod instances;
#[path = "tests/lifecycle.rs"]
mod lifecycle;
#[path = "tests/observers.rs"]
mod observers;
#[path = "tests/requirements.rs"]
mod requirements;
