use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_ecs::world::World;
use acacia_ecs::{Active, ChangeReader, Changed, IncludeInactive};
use criterion::{BatchSize, Criterion};

use super::helpers::{Position, Velocity, world_with_positions, world_with_positions_and_velocities};

fn bench_archetype_iteration(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let world = world_with_positions_and_velocities(10_000, sample_bias);

    criterion_case!(c, "ecs.iterate-10k-position-velocity", |b| {
        b.iter(|| {
            world.query_each::<(&Position, &Velocity), IncludeInactive, ()>(|(_, (pos, vel))| {
                std::hint::black_box((pos, vel));
            });
        });
    });
}

fn bench_change_reader_count(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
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
                world.query_each_mut::<&mut Position, IncludeInactive, ()>(|(_, mut position)| {
                    position.x += 1.0;
                });
            });
        },
    );
    group.finish();
}

fn bench_change_mutable_rows(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("change_journal_mutable_rows");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.mutable-rows.1000", 1_000_u32),
            ("ecs.mutable-rows.10000", 10_000_u32),
            ("ecs.mutable-rows.100000", 100_000_u32),
            ("ecs.mutable-rows.1000000", 1_000_000_u32),
        ],
        |b, &rows| {
            let mut world = world_with_positions(rows, sample_bias);
            b.iter(|| {
                world.query_each_mut::<&mut Position, IncludeInactive, ()>(|(_, mut position)| {
                    position.x += 1.0;
                });
            });
        },
    );
    group.finish();
}

fn bench_change_high_water_churn(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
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

fn bench_dynamic_change_scan_unrelated_rows(
    c: &mut Criterion<acacia_benchmark_support::Instructions>,
    sample_bias: u32,
) {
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

/// What a system reading `Changed` pays in a frame that changed nothing.
fn bench_settled_change_scan(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("settled_change_scan");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.settled-change-scan.64", 64_u32),
            ("ecs.settled-change-scan.10000", 10_000_u32),
            ("ecs.settled-change-scan.1000000", 1_000_000_u32),
        ],
        |b, &rows| {
            let world = world_with_positions(rows, sample_bias);
            let settled = ChangeReader::from_cursor(world.change_cursor());
            b.iter(|| {
                let mut reader = settled;
                world.query_each_tracked::<&Position, Active, Changed<Position>>(&mut reader, |position| {
                    std::hint::black_box(position);
                });
            });
        },
    );
    group.finish();
}

pub(crate) fn run(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    bench_archetype_iteration(c, sample_bias);
    bench_change_reader_count(c, sample_bias);
    bench_change_mutable_rows(c, sample_bias);
    bench_change_high_water_churn(c, sample_bias);
    bench_dynamic_change_scan_unrelated_rows(c, sample_bias);
    bench_settled_change_scan(c, sample_bias);
}
