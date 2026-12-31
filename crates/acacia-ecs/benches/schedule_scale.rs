use std::time::Duration;

use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_ecs::{ExecutionPlacement, Phase, PhaseExecutor, Schedule, ScheduleNodeKey, World};
use criterion::{BatchSize, Criterion};

use super::scale_nodes::ScaleNode;

/// Systems per conflict group in the realistic graph shape: each group shares
/// one written key, so the builder emits a dense edge set inside each group.
const CONFLICT_GROUPS: u64 = 64;

/// Static `(exclusive, declared)` registration counts per phase across the
/// engine's crates, the schedule a game reaches with every plugin added.
const ENGINE_PHASES: [(Phase, usize, usize); 7] = [
    (Phase::EarlyUpdate, 35, 8),
    (Phase::FixedUpdate, 5, 29),
    (Phase::Update, 8, 13),
    (Phase::LateUpdate, 34, 10),
    (Phase::PreRender, 41, 40),
    (Phase::Render, 1, 1),
    (Phase::PostRender, 3, 1),
];

fn unbuilt_executor(nodes: usize, writes: impl Fn(usize) -> u64) -> (PhaseExecutor, World) {
    let mut executor = PhaseExecutor::new();
    for index in 0..nodes {
        executor.add_system(ScaleNode::new(&[], &[writes(index)], Duration::ZERO));
    }
    (executor, World::new())
}

fn bench_graph_build(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("phase_executor_graph_build");
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.graph.groups.256", 256_usize),
            ("ecs.phase-executor.graph.groups.1024", 1_024_usize),
            ("ecs.phase-executor.graph.groups.4096", 4_096_usize),
        ],
        |b, &nodes| {
            b.iter_batched(
                || unbuilt_executor(nodes, |index| index as u64 % CONFLICT_GROUPS),
                |(mut executor, mut world)| {
                    executor.initialize(&mut world);
                    (executor, world)
                },
                BatchSize::PerIteration,
            );
        }
    );
    // Every system writes one key except the first, so the graph is dense
    // but still has two frontiers and takes the parallel path.
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.graph.dense.256", 256_usize),
            ("ecs.phase-executor.graph.dense.1024", 1_024_usize),
        ],
        |b, &nodes| {
            b.iter_batched(
                || unbuilt_executor(nodes, |index| u64::from(index == 0)),
                |(mut executor, mut world)| {
                    executor.initialize(&mut world);
                    (executor, world)
                },
                BatchSize::PerIteration,
            );
        }
    );
    group.finish();
}

fn bench_ready_scan(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("phase_executor_ready_scan");
    // Independent schedule-thread systems are all ready at once and none
    // goes to a worker, so the cost left is finding each ready node.
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.scan.256", 256_usize),
            ("ecs.phase-executor.scan.1024", 1_024_usize),
            ("ecs.phase-executor.scan.4096", 4_096_usize),
        ],
        |b, &nodes| {
            let mut executor = PhaseExecutor::new();
            for _ in 0..nodes {
                executor.add_schedule_thread_system(ScaleNode::new(&[], &[], Duration::ZERO));
            }
            let mut world = World::new();
            executor.initialize(&mut world);
            b.iter(|| executor.run(&mut world));
        }
    );
    group.finish();
}

fn engine_shaped_schedule(sample_bias: u32) -> Schedule {
    let mut schedule = Schedule::new();
    let mut state = u64::from(sample_bias).wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state >> 33
    };
    let mut key = 0;
    for (phase, exclusive, declared) in ENGINE_PHASES {
        for _ in 0..exclusive {
            schedule.add_exclusive_system(phase, |_: &mut World| {});
        }
        for _ in 0..declared {
            let mut reads: Vec<u64> = (0..4).map(|_| next() % 96).collect();
            reads.sort_unstable();
            reads.dedup();
            let write = 1_000 + next() % 96;
            key += 1;
            schedule.upsert_boxed_system(
                phase,
                ScheduleNodeKey::new(1, key),
                "",
                ExecutionPlacement::AnyWorker,
                ScaleNode::new(&reads, &[write], Duration::ZERO),
            );
        }
    }
    schedule
}

fn bench_engine_shape_initialize(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    let mut group = c.benchmark_group("schedule_unchanged_initialize");
    // The first initialize of a schedule of the engine's size: every phase
    // builds its graph once.
    criterion_case!(group, "ecs.schedule.initialize-first.engine-shape", |b| {
        b.iter_batched(
            || (engine_shaped_schedule(sample_bias), World::new()),
            |(mut schedule, mut world)| {
                schedule.initialize(&mut world);
                (schedule, world)
            },
            BatchSize::PerIteration,
        );
    });
    // What App::run_once adds to every frame it drives.
    criterion_case!(group, "ecs.schedule.initialize-unchanged.engine-shape", |b| {
        let mut schedule = engine_shaped_schedule(sample_bias);
        let mut world = World::new();
        schedule.initialize(&mut world);
        b.iter(|| schedule.initialize(&mut world));
    });
    group.finish();
}

pub(crate) fn run(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    bench_graph_build(c);
    bench_ready_scan(c);
    bench_engine_shape_initialize(c, sample_bias);
}
