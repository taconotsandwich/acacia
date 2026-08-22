use acacia_benchmark_support::criterion_case;
use acacia_ecs::{Query, SystemParam, WorldAccess};
use criterion::Criterion;

use super::helpers::{
    world_with_64_tables, world_with_positions_and_velocities, Position, Velocity,
};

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

pub(crate) fn run(c: &mut Criterion, sample_bias: u32) {
    bench_query_param(c, sample_bias);
}
