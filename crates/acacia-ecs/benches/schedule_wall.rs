use std::time::{Duration, Instant};

use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases, record_measurement};
use acacia_ecs::{PhaseExecutor, World};
use criterion::{Criterion, criterion_group, criterion_main};

mod scale_nodes;

use scale_nodes::ScaleNode;

/// Frames timed per Criterion iteration; each one is an observation.
const FRAMES: usize = 20;

/// A (1 ms) then B (10 ms) on one key, beside an independent D (10 ms).
/// Released when A finishes, B ends near 11 ms; if A's completion waits for
/// D, B starts after D and the frame takes about 20 ms. Instruction counts
/// cannot see that wait, so this case is timed.
fn dependent_workers() -> (PhaseExecutor, World) {
    let mut executor = PhaseExecutor::new();
    executor.add_system(ScaleNode::new(&[], &[0], Duration::from_millis(1)));
    executor.add_system(ScaleNode::new(&[], &[0], Duration::from_millis(10)));
    executor.add_system(ScaleNode::new(&[], &[1], Duration::from_millis(10)));
    let mut world = World::new();
    executor.initialize(&mut world);
    (executor, world)
}

/// Independent systems that return at once, so a frame costs what the
/// executor spends on handing them out and waiting for them. The first run
/// starts the pool, so it is left out of the frames a game repeats.
fn small_workers(systems: usize) -> (PhaseExecutor, World) {
    let mut executor = PhaseExecutor::new();
    for _ in 0..systems {
        executor.add_system(ScaleNode::new(&[], &[], Duration::ZERO));
    }
    let mut world = World::new();
    executor.initialize(&mut world);
    executor.run(&mut world);
    (executor, world)
}

fn time_frames(executor: &mut PhaseExecutor, world: &mut World, iterations: u64) -> Duration {
    let mut total = Duration::ZERO;
    for _ in 0..iterations * FRAMES as u64 {
        let start = Instant::now();
        executor.run(world);
        let elapsed = start.elapsed();
        record_measurement("nanoseconds", elapsed.as_nanos() as f64);
        total += elapsed;
    }
    total
}

fn benchmark_suite(c: &mut Criterion) {
    let mut group = c.benchmark_group("phase_executor_wall_clock");
    criterion_case!(group, "ecs.phase-executor.dependent-workers", |b| {
        let (mut executor, mut world) = dependent_workers();
        b.iter_custom(|iterations| time_frames(&mut executor, &mut world, iterations));
    });
    criterion_parameterized_cases!(
        group,
        [
            ("ecs.phase-executor.small-workers.2", 2_usize),
            ("ecs.phase-executor.small-workers.16", 16_usize),
        ],
        |b, &systems| {
            let (mut executor, mut world) = small_workers(systems);
            b.iter_custom(|iterations| time_frames(&mut executor, &mut world, iterations));
        },
    );
    group.finish();
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
