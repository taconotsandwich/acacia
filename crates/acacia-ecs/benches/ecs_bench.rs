use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use criterion::{criterion_group, criterion_main, BatchSize, Criterion};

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

fn bench_archetype_iteration(c: &mut Criterion, sample_bias: u32) {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");

    for i in 0..10_000u32 {
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: (i + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: 1.0 + sample_bias as f32,
                y: 0.0,
                z: 0.0,
            },
        );
    }

    criterion_case!(c, "ecs.iterate-10k-position-velocity", |b| {
        b.iter(|| {
            world.query_each::<(&Position, &Velocity), ()>(|(pos, vel)| {
                std::hint::black_box((pos, vel));
            });
        });
    });
}

fn world_with_positions(rows: u32, sample_bias: u32) -> World {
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

fn bench_change_reader_count(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("change_journal_reader_count");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.change-readers.0", 0_usize),
            ("ecs.change-readers.32", 32_usize),
            ("ecs.change-readers.1024", 1_024_usize),
            ("ecs.change-readers.16384", 16_384_usize),
        ],
        |b, &reader_count| {
            let mut world = world_with_positions(10_000, sample_bias);
            let readers = vec![ChangeReader::from_cursor(world.change_cursor()); reader_count];
            b.iter(|| {
                std::hint::black_box(&readers);
                world.query_each_mut::<&mut Position, ()>(|position| {
                    position.x += 1.0;
                });
            });
        },
    );
    group.finish();
}

fn bench_change_mutable_rows(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("change_journal_mutable_rows");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.mutable-rows.1000", 1_000_u32),
            ("ecs.mutable-rows.10000", 10_000_u32),
            ("ecs.mutable-rows.100000", 100_000_u32),
        ],
        |b, &rows| {
            let mut world = world_with_positions(rows, sample_bias);
            b.iter(|| {
                world.query_each_mut::<&mut Position, ()>(|position| {
                    position.x += 1.0;
                });
            });
        },
    );
    group.finish();
}

fn bench_change_high_water_churn(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("change_journal_high_water_churn");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.high-water-churn.100", 100_u32),
            ("ecs.high-water-churn.1000", 1_000_u32),
            ("ecs.high-water-churn.10000", 10_000_u32),
        ],
        |b, &rows| {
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
                                x: (index + sample_bias) as f32,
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
        },
    );
    group.finish();
}

fn bench_dynamic_change_scan_unrelated_rows(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("dynamic_change_scan_unrelated_rows");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.unrelated-change-scan.0", 0_u32),
            ("ecs.unrelated-change-scan.100000", 100_000_u32),
            ("ecs.unrelated-change-scan.1000000", 1_000_000_u32),
        ],
        |b, &unrelated_rows| {
            let mut world = World::new();
            let target = world.spawn_bundle((Position {
                x: sample_bias as f32,
                y: 0.0,
                z: 0.0,
            },));
            for index in 0..unrelated_rows {
                world.spawn_bundle((Velocity {
                    x: (index + sample_bias) as f32,
                    y: 0.0,
                    z: 0.0,
                },));
            }

            let reader = ChangeReader::from_cursor(world.change_cursor());
            world.get_component_mut::<Position>(target).unwrap().x += 1.0;
            let read = world.change_read(&reader);
            let type_id = acacia_core::ComponentTypeId::of::<Position>();
            assert_eq!(world.iter_component_changes_by_id(type_id, read).count(), 1);

            b.iter(|| {
                std::hint::black_box(world.iter_component_changes_by_id(type_id, read).count());
            });
        },
    );
    group.finish();
}

fn bench_structural_spawning(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("structural_spawn_10k");
    group.sample_size(20);

    criterion_case!(group, "ecs.structural-spawn.one-transition-bundle", |b| {
        b.iter_batched(
            World::new,
            |mut world| {
                for i in 0..10_000u32 {
                    world.spawn_bundle((
                        Position {
                            x: (i + sample_bias) as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                        Velocity {
                            x: 1.0 + sample_bias as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                        Health(i + sample_bias),
                        Team((i + sample_bias) % 4),
                    ));
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    criterion_case!(group, "ecs.structural-spawn.sequential-components", |b| {
        b.iter_batched(
            World::new,
            |mut world| {
                for i in 0..10_000u32 {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        Position {
                            x: (i + sample_bias) as f32,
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
                    world.insert(entity, Health(i + sample_bias));
                    world.insert(entity, Team((i + sample_bias) % 4));
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

fn benchmark_suite(c: &mut Criterion) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["core"])
        .expect("core sample must be valid before ECS benchmarks run");
    let sample_bias = u32::try_from(samples.workload_seed("core").unwrap() % 997).unwrap();
    bench_archetype_iteration(c, sample_bias);
    bench_change_reader_count(c, sample_bias);
    bench_change_mutable_rows(c, sample_bias);
    bench_change_high_water_churn(c, sample_bias);
    bench_dynamic_change_scan_unrelated_rows(c, sample_bias);
    bench_structural_spawning(c, sample_bias);
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
