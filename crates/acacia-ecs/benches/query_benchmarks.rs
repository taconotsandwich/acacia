use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_ecs::{Active, IncludeInactive, Query, SystemParam, WorldAccess};
use criterion::Criterion;

use super::helpers::{
    Position, Velocity, world_with_hierarchy_activity, world_with_mark_tables,
    world_with_positions_and_velocities,
};

fn bench_query_param(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("query_param");
    // Callgrind counts every thread's instructions, and idle workers spin
    // for as long as the host's load lets them, so the parallel walks run on
    // one worker: the parallel path and its task costs, counted repeatably.
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("build the one-worker pool for parallel walks");

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state =
        <Query<'_, (&Position, &Velocity), IncludeInactive> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.iter-10k", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let query =
                <Query<'_, (&Position, &Velocity), IncludeInactive> as SystemParam>::get_param(
                    &mut state, access,
                );
            for (_, (position, velocity)) in query.iter() {
                std::hint::black_box((position, velocity));
            }
        });
    });

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state =
        <Query<'_, &mut Position, IncludeInactive> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.iter-mut-10k", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let mut query = <Query<'_, &mut Position, IncludeInactive> as SystemParam>::get_param(
                &mut state, access,
            );
            for (_, position) in query.iter_mut() {
                position.x += 1.0;
            }
        });
    });

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state =
        <Query<'_, (&Position, &Velocity), IncludeInactive> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.par-each-10k", |b| {
        b.iter(|| {
            pool.install(|| {
                let access = WorldAccess::from_world(&mut world);
                let query =
                    <Query<'_, (&Position, &Velocity), IncludeInactive> as SystemParam>::get_param(
                        &mut state, access,
                    );
                query.par_each(|(_, (position, velocity))| {
                    std::hint::black_box((position, velocity));
                });
            });
        });
    });

    let mut world = world_with_positions_and_velocities(10_000, sample_bias);
    let mut state =
        <Query<'_, &mut Position, IncludeInactive> as SystemParam>::init_state(&mut world);
    criterion_case!(group, "ecs.query-param.par-each-mut-10k", |b| {
        b.iter(|| {
            pool.install(|| {
                let access = WorldAccess::from_world(&mut world);
                let mut query =
                    <Query<'_, &mut Position, IncludeInactive> as SystemParam>::get_param(
                        &mut state, access,
                    );
                query.par_each_mut(|(_, position)| {
                    position.x += 1.0;
                });
            });
        });
    });

    criterion_parameterized_cases!(
        group,
        [
            (
                "ecs.query-param.par-each-64-tables-64-rows",
                (64_u32, 64_u32)
            ),
            (
                "ecs.query-param.par-each-256-tables-16-rows",
                (256_u32, 16_u32)
            ),
        ],
        |b, &(tables, rows)| {
            let mut world = world_with_mark_tables(tables, rows, sample_bias);
            let mut state =
                <Query<'_, &Position, IncludeInactive> as SystemParam>::init_state(&mut world);
            b.iter(|| {
                pool.install(|| {
                    let access = WorldAccess::from_world(&mut world);
                    let query = <Query<'_, &Position, IncludeInactive> as SystemParam>::get_param(
                        &mut state, access,
                    );
                    query.par_each(|(_, position)| {
                        std::hint::black_box(position);
                    });
                });
            });
        }
    );

    let mut world = world_with_positions_and_velocities(1_000, sample_bias);
    let mut state =
        <Query<'_, (&Position, &mut Velocity), IncludeInactive> as SystemParam>::init_state(
            &mut world,
        );
    criterion_case!(group, "ecs.query-param.build-1-table", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let query =
                <Query<'_, (&Position, &mut Velocity), IncludeInactive> as SystemParam>::get_param(
                    &mut state, access,
                );
            std::hint::black_box(&query);
        });
    });

    let mut world = world_with_mark_tables(64, 16, sample_bias);
    let mut state =
        <Query<'_, (&Position, &mut Velocity), IncludeInactive> as SystemParam>::init_state(
            &mut world,
        );
    criterion_case!(group, "ecs.query-param.build-64-tables", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let query =
                <Query<'_, (&Position, &mut Velocity), IncludeInactive> as SystemParam>::get_param(
                    &mut state, access,
                );
            std::hint::black_box(&query);
        });
    });

    let mut world = world_with_mark_tables(64, 16, sample_bias);
    let mut state =
        <Query<'_, (&Position, &mut Velocity), IncludeInactive> as SystemParam>::init_state(
            &mut world,
        );
    criterion_case!(group, "ecs.query-param.iter-64-tables", |b| {
        b.iter(|| {
            let access = WorldAccess::from_world(&mut world);
            let mut query =
                <Query<'_, (&Position, &mut Velocity), IncludeInactive> as SystemParam>::get_param(
                    &mut state, access,
                );
            for (_, (position, velocity)) in query.iter_mut() {
                velocity.x += position.x;
            }
        });
    });

    criterion_parameterized_cases!(
        group,
        [
            ("ecs.query-param.iter-active-10k", 12_u32),
            ("ecs.query-param.iter-active-sparse-10k", 2_u32),
        ],
        |b, &active_groups_per_16| {
            let mut world =
                world_with_hierarchy_activity(10_000, active_groups_per_16, sample_bias);
            let mut state =
                <Query<'_, (&Position, &Velocity), Active> as SystemParam>::init_state(&mut world);
            b.iter(|| {
                let access = WorldAccess::from_world(&mut world);
                let query = <Query<'_, (&Position, &Velocity), Active> as SystemParam>::get_param(
                    &mut state, access,
                );
                for (position, velocity) in query.iter() {
                    std::hint::black_box((position, velocity));
                }
            });
        }
    );

    group.finish();
}

pub(crate) fn run(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    bench_query_param(c, sample_bias);
}
