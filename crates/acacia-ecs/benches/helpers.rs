use acacia_ecs::component::Component;
use acacia_ecs::world::World;

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Position {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
}

impl Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Velocity {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
}

impl Component for Velocity {
    fn name() -> &'static str {
        "Velocity"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Health(pub(crate) u32);

impl Component for Health {
    fn name() -> &'static str {
        "Health"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Team(pub(crate) u32);

impl Component for Team {
    fn name() -> &'static str {
        "Team"
    }
}

#[repr(C, align(8))]
pub(crate) struct Blob(pub(crate) [u8; 32]);

pub(crate) fn world_with_positions_and_velocities(rows: u32, sample_bias: u32) -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    for index in 0..rows {
        let entity = world.spawn();
        world.insert(
            entity,
            Position {
                x: (index + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            entity,
            Velocity {
                x: 1.0 + sample_bias as f32,
                y: 0.0,
                z: 0.0,
            },
        );
    }
    world
}

pub(crate) struct MarkA;

impl Component for MarkA {
    fn name() -> &'static str {
        "MarkA"
    }
}

pub(crate) struct MarkB;

impl Component for MarkB {
    fn name() -> &'static str {
        "MarkB"
    }
}

pub(crate) struct MarkC;

impl Component for MarkC {
    fn name() -> &'static str {
        "MarkC"
    }
}

pub(crate) struct MarkD;

impl Component for MarkD {
    fn name() -> &'static str {
        "MarkD"
    }
}

pub(crate) struct MarkE;

impl Component for MarkE {
    fn name() -> &'static str {
        "MarkE"
    }
}

pub(crate) struct MarkF;

impl Component for MarkF {
    fn name() -> &'static str {
        "MarkF"
    }
}

pub(crate) fn world_with_64_tables(sample_bias: u32) -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<MarkA>("MarkA");
    world.register_component::<MarkB>("MarkB");
    world.register_component::<MarkC>("MarkC");
    world.register_component::<MarkD>("MarkD");
    world.register_component::<MarkE>("MarkE");
    world.register_component::<MarkF>("MarkF");
    for mask in 0..64u32 {
        for index in 0..16u32 {
            let entity = world.spawn();
            world.insert(
                entity,
                Position {
                    x: (mask * 16 + index + sample_bias) as f32,
                    y: 0.0,
                    z: 0.0,
                },
            );
            world.insert(
                entity,
                Velocity {
                    x: 1.0 + sample_bias as f32,
                    y: 0.0,
                    z: 0.0,
                },
            );
            if (mask & 1) != 0 {
                world.insert(entity, MarkA);
            }
            if (mask & 2) != 0 {
                world.insert(entity, MarkB);
            }
            if (mask & 4) != 0 {
                world.insert(entity, MarkC);
            }
            if (mask & 8) != 0 {
                world.insert(entity, MarkD);
            }
            if (mask & 16) != 0 {
                world.insert(entity, MarkE);
            }
            if (mask & 32) != 0 {
                world.insert(entity, MarkF);
            }
        }
    }
    world
}

pub(crate) fn world_with_positions(rows: u32, sample_bias: u32) -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    for index in 0..rows {
        let entity = world.spawn();
        world.insert(
            entity,
            Position {
                x: (index + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
    }
    world
}
