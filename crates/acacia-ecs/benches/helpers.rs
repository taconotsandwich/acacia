use acacia_ecs::component::Component;
use acacia_ecs::world::World;
use acacia_ecs::{Children, Parent};

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Position {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
}

impl Component for Position {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::copy();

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
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::copy();

    fn name() -> &'static str {
        "Velocity"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Health(pub(crate) u32);

impl Component for Health {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::copy();

    fn name() -> &'static str {
        "Health"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct Team(pub(crate) u32);

impl Component for Team {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::copy();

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
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkA"
    }
}

pub(crate) struct MarkB;

impl Component for MarkB {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkB"
    }
}

pub(crate) struct MarkC;

impl Component for MarkC {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkC"
    }
}

pub(crate) struct MarkD;

impl Component for MarkD {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkD"
    }
}

pub(crate) struct MarkE;

impl Component for MarkE {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkE"
    }
}

pub(crate) struct MarkF;

impl Component for MarkF {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkF"
    }
}

/// `rows` position/velocity entities parented in groups of 64 (one change
/// chunk each); the parents of all but `active_groups_per_16` of every 16
/// groups are disabled, so whole chunks are inactive in hierarchy.
pub(crate) fn world_with_hierarchy_activity(rows: u32, active_groups_per_16: u32, sample_bias: u32) -> World {
    const GROUP_ROWS: u32 = 64;
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    for group in 0..rows.div_ceil(GROUP_ROWS) {
        let parent = world.spawn();
        for index in group * GROUP_ROWS..((group + 1) * GROUP_ROWS).min(rows) {
            let child = world.spawn();
            world.insert(
                child,
                Position {
                    x: (index + sample_bias) as f32,
                    y: 0.0,
                    z: 0.0,
                },
            );
            world.insert(child, Velocity { x: 1.0, y: 0.0, z: 0.0 });
            world.set_parent(child, parent);
        }
        if group % 16 >= active_groups_per_16 {
            world.set_active(parent, false);
        }
    }
    world
}

pub(crate) struct MarkG;

impl Component for MarkG {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkG"
    }
}

pub(crate) struct MarkH;

impl Component for MarkH {
    const CLONE: acacia_ecs::component::ComponentClone<Self> = acacia_ecs::component::ComponentClone::never();

    fn name() -> &'static str {
        "MarkH"
    }
}

/// `tables` position/velocity tables of `rows` rows each, told apart by up to
/// eight marker components.
pub(crate) fn world_with_mark_tables(tables: u32, rows: u32, sample_bias: u32) -> World {
    assert!(tables <= 256, "eight markers distinguish at most 256 tables");
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<MarkA>("MarkA");
    world.register_component::<MarkB>("MarkB");
    world.register_component::<MarkC>("MarkC");
    world.register_component::<MarkD>("MarkD");
    world.register_component::<MarkE>("MarkE");
    world.register_component::<MarkF>("MarkF");
    world.register_component::<MarkG>("MarkG");
    world.register_component::<MarkH>("MarkH");
    for mask in 0..tables {
        for index in 0..rows {
            let entity = world.spawn();
            world.insert(
                entity,
                Position {
                    x: (mask * rows + index + sample_bias) as f32,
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
            if (mask & 64) != 0 {
                world.insert(entity, MarkG);
            }
            if (mask & 128) != 0 {
                world.insert(entity, MarkH);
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
