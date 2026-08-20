use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_ecs::{IntoSystem, PhaseExecutor, Res, Resource, World};
use criterion::{criterion_group, criterion_main, Criterion};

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

fn add_declared_system(executor: &mut PhaseExecutor) {
    executor.add_system(Box::new(declared_work.into_system()));
}

fn add_world_barrier(executor: &mut PhaseExecutor) {
    executor.add_exclusive_system(Box::new(|world: &mut World| {
        exercise_workload(&world.resource::<ScheduleWorkload>());
    }));
}

fn initialized_executor(
    sample_bias: u32,
    configure: impl FnOnce(&mut PhaseExecutor),
) -> (PhaseExecutor, World) {
    let mut world = World::new();
    world.insert_resource(ScheduleWorkload::new(sample_bias));
    let mut executor = PhaseExecutor::new();
    configure(&mut executor);
    executor.initialize(&mut world);
    (executor, world)
}

fn add_interleaved_nodes(
    executor: &mut PhaseExecutor,
    declared_systems: usize,
    world_barriers: usize,
) {
    let mut barriers_added = 0;
    for system_index in 0..declared_systems {
        add_declared_system(executor);
        let target_barriers =
            ((system_index + 1) * world_barriers + declared_systems / 2) / declared_systems;
        while barriers_added < target_barriers {
            add_world_barrier(executor);
            barriers_added += 1;
        }
    }
}

fn bench_declared_systems_without_barriers(c: &mut Criterion, sample_bias: u32) {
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

fn bench_world_barriers(c: &mut Criterion, sample_bias: u32) {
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
            b.iter(|| executor.run(&mut world));
        },
    );
    group.finish();
}

fn bench_world_exclusive_only(c: &mut Criterion, sample_bias: u32) {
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

fn benchmark_suite(c: &mut Criterion) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["core"])
        .expect("core sample must be valid before ECS schedule benchmarks run");
    let sample_bias = u32::try_from(samples.workload_seed("core").unwrap() % 997).unwrap();
    bench_declared_systems_without_barriers(c, sample_bias);
    bench_world_barriers(c, sample_bias);
    bench_world_exclusive_only(c, sample_bias);
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
