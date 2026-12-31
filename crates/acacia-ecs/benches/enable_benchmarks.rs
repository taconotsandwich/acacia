use acacia_benchmark_support::criterion_case;
use acacia_ecs::ComponentTypeId;
use acacia_ecs::component::{Health, Position};
use acacia_ecs::world::World;
use criterion::Criterion;

const ROWS: u32 = 1_000;

pub(crate) fn run(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    // The by-id read of a component's enable bit, as script dispatch asks it
    // for every script instance each frame. Two tables, every fourth
    // component disabled.
    criterion_case!(c, "ecs.enable.read-by-id.1000", |b| {
        let mut world = World::new();
        let health = world.register_component::<Health>("Health");
        world.register_component::<Position>("Position");
        let mut entities = Vec::new();
        for index in 0..ROWS {
            let entity = world.spawn();
            world.insert(
                entity,
                Health {
                    hp: index + sample_bias,
                },
            );
            if index % 2 == 0 {
                world.insert(entity, Position { x: 0.0, y: 0.0, z: 0.0 });
            }
            if index % 4 == 0 {
                world.set_component_enabled::<Health>(entity, false);
            }
            entities.push(entity);
        }
        b.iter(|| {
            let mut enabled = 0_u32;
            for &entity in &entities {
                enabled += u32::from(read_enabled(&world, entity, health));
            }
            std::hint::black_box(enabled)
        });
    });
}

pub(crate) fn run_activity(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    // Whether an entity is active in the hierarchy, as script dispatch asks
    // for every script instance each frame. Every fourth entity is inactive
    // itself, so the reads cross two tables.
    criterion_case!(c, "ecs.active.read-in-hierarchy.1000", |b| {
        let mut world = World::new();
        world.register_component::<Health>("Health");
        let mut entities = Vec::new();
        for index in 0..ROWS {
            let entity = world.spawn();
            world.insert(
                entity,
                Health {
                    hp: index + sample_bias,
                },
            );
            if index % 4 == 0 {
                world.set_active(entity, false);
            }
            entities.push(entity);
        }
        b.iter(|| {
            let mut active = 0_u32;
            for &entity in &entities {
                active += u32::from(world.is_active_in_hierarchy(entity));
            }
            std::hint::black_box(active)
        });
    });
}

#[expect(
    clippy::disallowed_methods,
    reason = "this case measures the enable owners' by-id read"
)]
fn read_enabled(world: &World, entity: acacia_ecs::Entity, component: ComponentTypeId) -> bool {
    world.is_instance_enabled_by_id(entity, component, 0)
}
