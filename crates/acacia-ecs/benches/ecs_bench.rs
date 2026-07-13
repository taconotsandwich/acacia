use criterion::{criterion_group, criterion_main, BatchSize, Criterion};

use acacia_ecs::component::Component;
use acacia_ecs::world::World;

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

impl Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}

impl Component for Velocity {
    fn name() -> &'static str {
        "Velocity"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct Health(u32);

impl Component for Health {
    fn name() -> &'static str {
        "Health"
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct Team(u32);

impl Component for Team {
    fn name() -> &'static str {
        "Team"
    }
}

fn bench_archetype_iteration(c: &mut Criterion) {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");

    for i in 0..10_000u32 {
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: i as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
    }

    c.bench_function("iterate_10k_entities_position_velocity", |b| {
        b.iter(|| {
            world.query_each::<(&Position, &Velocity), ()>(|(pos, vel)| {
                std::hint::black_box((pos, vel));
            });
        });
    });
}

fn bench_structural_spawning(c: &mut Criterion) {
    let mut group = c.benchmark_group("structural_spawn_10k");
    group.sample_size(20);

    group.bench_function("one_transition_bundle", |b| {
        b.iter_batched(
            World::new,
            |mut world| {
                for i in 0..10_000u32 {
                    world.spawn_bundle((
                        Position {
                            x: i as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                        Velocity {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        Health(i),
                        Team(i % 4),
                    ));
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    group.bench_function("sequential_components", |b| {
        b.iter_batched(
            World::new,
            |mut world| {
                for i in 0..10_000u32 {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        Position {
                            x: i as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    world.insert(
                        entity,
                        Velocity {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    world.insert(entity, Health(i));
                    world.insert(entity, Team(i % 4));
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    group.finish();
}

criterion_group!(
    benches,
    bench_archetype_iteration,
    bench_structural_spawning
);
criterion_main!(benches);
