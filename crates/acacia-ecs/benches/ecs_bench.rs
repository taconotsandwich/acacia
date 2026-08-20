use std::alloc::Layout;
use std::mem::ManuallyDrop;

use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_core::{CloneFn, ComponentTypeId, DropFn};
use criterion::{criterion_group, criterion_main, BatchSize, Criterion};

use acacia_ecs::component::Component;
use acacia_ecs::world::World;
use acacia_ecs::{ChangeReader, Query, SystemParam, WorldAccess};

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

#[repr(C, align(8))]
struct Blob([u8; 32]);

fn world_with_positions_and_velocities(rows: u32, sample_bias: u32) -> World {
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

struct MarkA;

impl Component for MarkA {
    fn name() -> &'static str {
        "MarkA"
    }
}

struct MarkB;

impl Component for MarkB {
    fn name() -> &'static str {
        "MarkB"
    }
}

struct MarkC;

impl Component for MarkC {
    fn name() -> &'static str {
        "MarkC"
    }
}

struct MarkD;

impl Component for MarkD {
    fn name() -> &'static str {
        "MarkD"
    }
}

struct MarkE;

impl Component for MarkE {
    fn name() -> &'static str {
        "MarkE"
    }
}

struct MarkF;

impl Component for MarkF {
    fn name() -> &'static str {
        "MarkF"
    }
}

fn world_with_64_tables(sample_bias: u32) -> World {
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

fn bench_archetype_iteration(c: &mut Criterion, sample_bias: u32) {
    let world = world_with_positions_and_velocities(10_000, sample_bias);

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

fn bench_dynamic_component(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("dynamic_component_10k");
    group.sample_size(20);
    let layout = Layout::from_size_align(32, 8).unwrap();

    let insert_id = ComponentTypeId::next_dynamic();
    criterion_case!(group, "ecs.dynamic-component.insert-10k", |b| {
        b.iter_batched(
            || {
                let mut world = World::new();
                world.register_component::<Position>("Position");
                world.component_registry_mut().register_by_id(
                    insert_id,
                    layout,
                    None,
                    None,
                    "DynamicBlob",
                );
                let mut entities = Vec::with_capacity(10_000);
                for index in 0..10_000u32 {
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
                (world, entities)
            },
            |(mut world, entities)| {
                for (index, entity) in entities.into_iter().enumerate() {
                    let byte = (u32::try_from(index).unwrap() + sample_bias) as u8;
                    let blob = Blob([byte; 32]);
                    world
                        .add_component_by_id(entity, insert_id, &blob.0)
                        .unwrap();
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    let read_id = ComponentTypeId::next_dynamic();
    let mut read_world = World::new();
    read_world.register_component::<Position>("Position");
    read_world
        .component_registry_mut()
        .register_by_id(read_id, layout, None, None, "DynamicBlob");
    let mut read_entities = Vec::with_capacity(10_000);
    for index in 0..10_000u32 {
        let entity = read_world.spawn();
        read_world.insert(
            entity,
            Position {
                x: (index + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        let blob = Blob([(index + sample_bias) as u8; 32]);
        read_world
            .add_component_by_id(entity, read_id, &blob.0)
            .unwrap();
        read_entities.push(entity);
    }
    criterion_case!(group, "ecs.dynamic-component.read-10k", |b| {
        b.iter(|| {
            let mut sum = 0u64;
            for &entity in &read_entities {
                let mut buf = [0u8; 32];
                // SAFETY: `buf` provides 32 writable bytes for the registered 32-byte component.
                let copied = unsafe {
                    read_world.get_component_bytes_by_id(
                        entity,
                        read_id,
                        buf.as_mut_ptr(),
                        buf.len(),
                    )
                };
                debug_assert_eq!(copied, Some(32));
                sum += u64::from(buf[0]);
            }
            std::hint::black_box(sum)
        });
    });

    let despawn_id = ComponentTypeId::next_dynamic();
    criterion_case!(group, "ecs.dynamic-component.despawn-10k", |b| {
        b.iter_batched(
            || {
                let mut world = World::new();
                world.register_component::<Position>("Position");
                world.component_registry_mut().register_by_id(
                    despawn_id,
                    layout,
                    Some(DropFn::new(layout, |bytes| {
                        std::hint::black_box(bytes);
                    })),
                    None,
                    "DynamicBlob",
                );
                let mut entities = Vec::with_capacity(10_000);
                for index in 0..10_000u32 {
                    let entity = world.spawn();
                    world.insert(
                        entity,
                        Position {
                            x: (index + sample_bias) as f32,
                            y: 0.0,
                            z: 0.0,
                        },
                    );
                    let blob = ManuallyDrop::new(Blob([(index + sample_bias) as u8; 32]));
                    world
                        .add_component_by_id(entity, despawn_id, &blob.0)
                        .unwrap();
                    entities.push(entity);
                }
                (world, entities)
            },
            |(mut world, entities)| {
                for entity in entities {
                    world.despawn(entity);
                }
                std::hint::black_box(world)
            },
            BatchSize::LargeInput,
        );
    });

    let snapshot_id = ComponentTypeId::next_dynamic();
    let mut snapshot_world = World::new();
    snapshot_world.register_clonable_component::<Position>("Position");
    let clone_fn = Some(CloneFn::new(layout, |source, destination| {
        destination.copy_from_slice(source);
    }));
    snapshot_world.component_registry_mut().register_by_id(
        snapshot_id,
        layout,
        None,
        clone_fn,
        "DynamicBlob",
    );
    for index in 0..10_000u32 {
        let entity = snapshot_world.spawn();
        snapshot_world.insert(
            entity,
            Position {
                x: (index + sample_bias) as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        let blob = Blob([(index + sample_bias) as u8; 32]);
        snapshot_world
            .add_component_by_id(entity, snapshot_id, &blob.0)
            .unwrap();
    }
    criterion_case!(group, "ecs.dynamic-component.snapshot-10k", |b| {
        b.iter(|| std::hint::black_box(snapshot_world.snapshot()));
    });

    group.finish();
}

fn bench_query_param(c: &mut Criterion, sample_bias: u32) {
    let mut group = c.benchmark_group("query_param");

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state = <Query<'_, (&Position, &Velocity)> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.iter-10k", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let query =
                <Query<'_, (&Position, &Velocity)> as SystemParam>::get_param(&mut state, access);
            for (position, velocity) in query.iter() {
                std::hint::black_box((position, velocity));
            }
        });
    });

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state = <Query<'_, &mut Position> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.iter-mut-10k", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let mut query =
                <Query<'_, &mut Position> as SystemParam>::get_param(&mut state, access);
            for position in query.iter_mut() {
                position.x += 1.0;
            }
        });
    });

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state = <Query<'_, (&Position, &Velocity)> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.par-each-10k", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let query =
                <Query<'_, (&Position, &Velocity)> as SystemParam>::get_param(&mut state, access);
            query.par_each(|(position, velocity)| {
                std::hint::black_box((position, velocity));
            });
        });
    });

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state = <Query<'_, &mut Position> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.par-each-mut-10k", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let mut query =
                <Query<'_, &mut Position> as SystemParam>::get_param(&mut state, access);
            query.par_each_mut(|position| {
                position.x += 1.0;
            });
        });
    });

    let mut world = world_with_64_tables(sample_bias);
    let mut state = <Query<'_, (&Position, &mut Velocity)> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.build-64-tables", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let query = <Query<'_, (&Position, &mut Velocity)> as SystemParam>::get_param(
                &mut state, access,
            );
            std::hint::black_box(&query);
        });
    });

    let mut world = world_with_64_tables(sample_bias);
    let mut state = <Query<'_, (&Position, &mut Velocity)> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.iter-64-tables", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let mut query = <Query<'_, (&Position, &mut Velocity)> as SystemParam>::get_param(
                &mut state, access,
            );
            for (position, velocity) in query.iter_mut() {
                velocity.x += position.x;
            }
        });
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
    bench_dynamic_component(c, sample_bias);
    bench_query_param(c, sample_bias);
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
