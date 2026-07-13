use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};

use acacia_ecs::component::Component;
use acacia_ecs::world::World;
use acacia_ecs::ChangeReader;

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

fn world_with_positions(rows: u32) -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    for index in 0..rows {
        let entity = world.spawn();
        world.insert(
            entity,
            Position {
                x: index as f32,
                y: 0.0,
                z: 0.0,
            },
        );
    }
    world
}

fn bench_change_reader_count(c: &mut Criterion) {
    let mut group = c.benchmark_group("change_journal_reader_count");
    for reader_count in [0usize, 32, 1024, 16_384] {
        let mut world = world_with_positions(10_000);
        let readers = vec![ChangeReader::from_cursor(world.change_cursor()); reader_count];
        group.bench_function(BenchmarkId::from_parameter(reader_count), |b| {
            b.iter(|| {
                std::hint::black_box(&readers);
                world.query_each_mut::<&mut Position, ()>(|position| {
                    position.x += 1.0;
                });
            });
        });
    }
    group.finish();
}

fn bench_change_mutable_rows(c: &mut Criterion) {
    let mut group = c.benchmark_group("change_journal_mutable_rows");
    for rows in [1_000u32, 10_000, 100_000] {
        let mut world = world_with_positions(rows);
        group.bench_function(BenchmarkId::from_parameter(rows), |b| {
            b.iter(|| {
                world.query_each_mut::<&mut Position, ()>(|position| {
                    position.x += 1.0;
                });
            });
        });
    }
    group.finish();
}

fn bench_change_high_water_churn(c: &mut Criterion) {
    let mut group = c.benchmark_group("change_journal_high_water_churn");
    for rows in [100u32, 1_000, 10_000] {
        group.bench_function(BenchmarkId::from_parameter(rows), |b| {
            b.iter_batched(
                || {
                    let mut world = World::new();
                    world.register_component::<Position>("Position");
                    world
                },
                |mut world| {
                    let mut entities = Vec::with_capacity(rows as usize);
                    for index in 0..rows {
                        let entity = world.spawn();
                        world.insert(
                            entity,
                            Position {
                                x: index as f32,
                                y: 0.0,
                                z: 0.0,
                            },
                        );
                        entities.push(entity);
                    }
                    for entity in entities {
                        world.despawn(entity);
                    }
                    std::hint::black_box(world.change_cursor());
                },
                BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

fn bench_dynamic_change_scan_unrelated_rows(c: &mut Criterion) {
    let mut group = c.benchmark_group("dynamic_change_scan_unrelated_rows");
    for unrelated_rows in [0u32, 100_000, 1_000_000] {
        let mut world = World::new();
        let target = world.spawn_bundle((Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },));
        for index in 0..unrelated_rows {
            world.spawn_bundle((Velocity {
                x: index as f32,
                y: 0.0,
                z: 0.0,
            },));
        }

        let reader = ChangeReader::from_cursor(world.change_cursor());
        world.get_component_mut::<Position>(target).unwrap().x += 1.0;
        let read = world.change_read(&reader);
        let type_id = acacia_core::ComponentTypeId::of::<Position>();
        assert_eq!(world.iter_component_changes_by_id(type_id, read).count(), 1);

        group.bench_function(BenchmarkId::from_parameter(unrelated_rows), |b| {
            b.iter(|| {
                std::hint::black_box(world.iter_component_changes_by_id(type_id, read).count());
            });
        });
    }
    group.finish();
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
    bench_change_reader_count,
    bench_change_mutable_rows,
    bench_change_high_water_churn,
    bench_dynamic_change_scan_unrelated_rows,
    bench_structural_spawning
);
criterion_main!(benches);
