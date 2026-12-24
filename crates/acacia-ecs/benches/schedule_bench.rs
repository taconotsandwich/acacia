use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_ecs::schedule::IntoSystemConfig;
use acacia_ecs::{IntoSystem, PhaseExecutor, Res, Resource, World, resource_changed, resource_exists};
use criterion::{Criterion, criterion_main};

mod scale_nodes;
mod schedule_scale;

const WORK_ITEMS: usize = 64;
const FIXED_DECLARED_SYSTEMS: usize = 16;
const EXCLUSIVE_ONLY_BARRIERS: usize = 16;

struct ScheduleWorkload {
    values: [u64; WORK_ITEMS],
}

impl ScheduleWorkload {
    fn new(sample_bias: u32) -> Self {
        let mut state = u64::from(sample_bias).wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut values = [0; WORK_ITEMS];
        for (index, value) in values.iter_mut().enumerate() {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *value = state ^ index as u64;
        }
        Self { values }
    }
}

impl Resource for ScheduleWorkload {}

fn exercise_workload(workload: &ScheduleWorkload) {
    let mut accumulator = workload.values[0];
    for &value in &workload.values[1..] {
        accumulator = accumulator
            .rotate_left(7)
            .wrapping_add(value)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    std::hint::black_box(accumulator);
}

fn declared_work(workload: Res<ScheduleWorkload>) {
    exercise_workload(&workload);
}

/// Counts declared systems that run after a world barrier, so the barrier
/// cases can prove their barriers sit between declared work.
#[derive(Default)]
struct InterleavingProbe {
    barriers_run: AtomicUsize,
    declared_after_barrier: AtomicUsize,
}

impl Resource for InterleavingProbe {}

fn interleaved_work(workload: Res<ScheduleWorkload>, probe: Res<InterleavingProbe>) {
    if probe.barriers_run.load(Ordering::Relaxed) > 0 {
        probe.declared_after_barrier.fetch_add(1, Ordering::Relaxed);
    }
    exercise_workload(&workload);
}

fn add_declared_system(executor: &mut PhaseExecutor) {
    executor.add_system(Box::new(declared_work.into_system()));
}

fn add_schedule_thread_system(executor: &mut PhaseExecutor) {
    executor.add_schedule_thread_system(Box::new(declared_work.into_system()));
}

fn add_serialized_declared_systems(executor: &mut PhaseExecutor, declared_systems: usize) {
    let mut previous_set = None;
    for system_index in 0..declared_systems {
        let set = format!("serialized-{system_index}");
        executor.add_system_to_set(&set, Box::new(declared_work.into_system()));
        if let Some(previous_set) = previous_set.as_deref() {
            executor.configure_set_order(previous_set, &set);
        }
        previous_set = Some(set);
    }
}

fn add_world_barrier(executor: &mut PhaseExecutor) {
    executor.add_exclusive_system(|world: &mut World| {
        exercise_workload(&world.resource::<ScheduleWorkload>());
    });
}

fn initialized_executor(sample_bias: u32, configure: impl FnOnce(&mut PhaseExecutor)) -> (PhaseExecutor, World) {
    let mut world = World::new();
    world.insert_resource(ScheduleWorkload::new(sample_bias));
    world.insert_resource(InterleavingProbe::default());
    let mut executor = PhaseExecutor::new();
    configure(&mut executor);
    executor.initialize(&mut world);
    (executor, world)
}

/// Spread barriers through the declared systems with explicit set ordering.
/// Without it, the executor places every world-exclusive node after the
/// declared ones, and no barrier ever splits a parallel frontier.
fn add_interleaved_nodes(executor: &mut PhaseExecutor, declared_systems: usize, world_barriers: usize) {
    let mut barriers_added = 0;
    let mut work_set = String::from("work-0");
    let mut previous_barrier: Option<String> = None;
    for system_index in 0..declared_systems {
        executor.add_system_to_set(&work_set, Box::new(interleaved_work.into_system()));
        let target_barriers = ((system_index + 1) * world_barriers + declared_systems / 2) / declared_systems;
        while barriers_added < target_barriers {
            let barrier_set = format!("barrier-{barriers_added}");
            executor.add_exclusive_system_to_set(&barrier_set, |world: &mut World| {
                world
                    .resource::<InterleavingProbe>()
                    .barriers_run
                    .fetch_add(1, Ordering::Relaxed);
                exercise_workload(&world.resource::<ScheduleWorkload>());
            });
            executor.configure_set_order(&work_set, &barrier_set);
            if let Some(previous_barrier) = &previous_barrier {
                executor.configure_set_order(previous_barrier, &barrier_set);
            }
            barriers_added += 1;
            work_set = format!("work-{barriers_added}");
            executor.configure_set_order(&barrier_set, &work_set);
            previous_barrier = Some(barrier_set);
        }
    }
}

fn bench_declared_systems_without_barriers(
    c: &mut Criterion<acacia_benchmark_support::Instructions>,
    sample_bias: u32,
) {
    let mut group = c.benchmark_group("phase_executor_declared_systems_without_barriers");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.declared.1", 1_usize),
            ("ecs.phase-executor.declared.4", 4_usize),
            ("ecs.phase-executor.declared.16", 16_usize),
        ],
        |b, &declared_systems| {
            let (mut executor, mut world) = initialized_executor(sample_bias, |executor| {
                for _ in 0..declared_systems {
                    add_declared_system(executor);
                }
            });
            b.iter(|| executor.run(&mut world));
        },
    );
    group.finish();
}

/// The system of `declared.1` under a condition that holds in every run, and
/// under one that has held once.
fn bench_conditional_system(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("phase_executor_conditional_system");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.run-if.runs", false),
            ("ecs.phase-executor.run-if.skips", true),
        ],
        |b, &skips| {
            let (mut executor, mut world) = initialized_executor(sample_bias, |executor| {
                let config = if skips {
                    declared_work.run_if(resource_changed::<ScheduleWorkload>())
                } else {
                    declared_work.run_if(resource_exists::<ScheduleWorkload>())
                };
                executor.add_system(config.into_boxed_system());
            });
            executor.run(&mut world);
            b.iter(|| executor.run(&mut world));
        },
    );
    group.finish();
}

fn bench_schedule_thread_systems(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("phase_executor_schedule_thread_systems");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.schedule-thread.1", 1_usize),
            ("ecs.phase-executor.schedule-thread.4", 4_usize),
            ("ecs.phase-executor.schedule-thread.16", 16_usize),
        ],
        |b, &declared_systems| {
            let (mut executor, mut world) = initialized_executor(sample_bias, |executor| {
                for _ in 0..declared_systems {
                    add_schedule_thread_system(executor);
                }
            });
            b.iter(|| executor.run(&mut world));
        },
    );
    group.finish();
}

fn bench_serialized_declared_systems(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("phase_executor_serialized_declared_systems");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.serialized.1", 1_usize),
            ("ecs.phase-executor.serialized.4", 4_usize),
            ("ecs.phase-executor.serialized.16", 16_usize),
        ],
        |b, &declared_systems| {
            let (mut executor, mut world) = initialized_executor(sample_bias, |executor| {
                add_serialized_declared_systems(executor, declared_systems);
            });
            b.iter(|| executor.run(&mut world));
        },
    );
    group.finish();
}

fn bench_world_barriers(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("phase_executor_world_barriers");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.barriers.1", 1_usize),
            ("ecs.phase-executor.barriers.4", 4_usize),
            ("ecs.phase-executor.barriers.16", 16_usize),
        ],
        |b, &world_barriers| {
            let (mut executor, mut world) = initialized_executor(sample_bias, |executor| {
                add_interleaved_nodes(executor, FIXED_DECLARED_SYSTEMS, world_barriers);
            });
            executor.run(&mut world);
            let declared_after_barrier = world
                .resource::<InterleavingProbe>()
                .declared_after_barrier
                .load(Ordering::Relaxed);
            assert!(
                declared_after_barrier > 0,
                "world barriers must run between declared systems"
            );
            b.iter(|| executor.run(&mut world));
        },
    );
    group.finish();
}

fn bench_world_exclusive_only(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("phase_executor_world_exclusive_only");
    criterion_case!(group, "ecs.phase-executor.exclusive-only.16", |b| {
        let (mut executor, mut world) = initialized_executor(sample_bias, |executor| {
            for _ in 0..EXCLUSIVE_ONLY_BARRIERS {
                add_world_barrier(executor);
            }
        });
        b.iter(|| executor.run(&mut world));
    });
    group.finish();
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before ECS schedule benchmarks run");
    let sample_bias = u32::try_from(samples.workload_seed("sample-core").unwrap() % 997).unwrap();
    bench_declared_systems_without_barriers(c, sample_bias);
    bench_conditional_system(c, sample_bias);
    bench_schedule_thread_systems(c, sample_bias);
    bench_serialized_declared_systems(c, sample_bias);
    bench_world_barriers(c, sample_bias);
    bench_world_exclusive_only(c, sample_bias);
    schedule_scale::run(c, sample_bias);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
