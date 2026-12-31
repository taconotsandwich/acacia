use acacia_animation3d::systems::benchmarks::lod::LodCrowdWorkload;
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases, instruction_group};
use criterion::{BatchSize, Criterion, criterion_main};

fn lod_crowd(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("animation.lod");
    criterion_parameterized_cases!(
        group,
        [
            ("animation.lod.cold.independent.1.0", (1, false, 0)),
            ("animation.lod.cold.independent.1.1", (1, false, 1)),
            ("animation.lod.cold.independent.1.2", (1, false, 2)),
            ("animation.lod.cold.shared.1.0", (1, true, 0)),
            ("animation.lod.cold.shared.1.1", (1, true, 1)),
            ("animation.lod.cold.shared.1.2", (1, true, 2)),
            ("animation.lod.cold.independent.64.0", (64, false, 0)),
            ("animation.lod.cold.independent.64.1", (64, false, 1)),
            ("animation.lod.cold.independent.64.2", (64, false, 2)),
            ("animation.lod.cold.shared.64.0", (64, true, 0)),
            ("animation.lod.cold.shared.64.1", (64, true, 1)),
            ("animation.lod.cold.shared.64.2", (64, true, 2)),
        ],
        |b, &(count, shared, lod)| {
            b.iter_batched_ref(
                || LodCrowdWorkload::new(count, shared, lod),
                LodCrowdWorkload::frame,
                BatchSize::PerIteration,
            );
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("animation.lod.steady.independent.1.0", (1, false, 0)),
            ("animation.lod.steady.independent.1.1", (1, false, 1)),
            ("animation.lod.steady.independent.1.2", (1, false, 2)),
            ("animation.lod.steady.shared.1.0", (1, true, 0)),
            ("animation.lod.steady.shared.1.1", (1, true, 1)),
            ("animation.lod.steady.shared.1.2", (1, true, 2)),
            ("animation.lod.steady.independent.64.0", (64, false, 0)),
            ("animation.lod.steady.independent.64.1", (64, false, 1)),
            ("animation.lod.steady.independent.64.2", (64, false, 2)),
            ("animation.lod.steady.shared.64.0", (64, true, 0)),
            ("animation.lod.steady.shared.64.1", (64, true, 1)),
            ("animation.lod.steady.shared.64.2", (64, true, 2)),
        ],
        |b, &(count, shared, lod)| {
            let mut workload = LodCrowdWorkload::new(count, shared, lod);
            workload.frame();
            b.iter(|| workload.steady());
        }
    );
    criterion_parameterized_cases!(
        group,
        [
            ("animation.lod.keyed.independent.1.0", (1, 61)),
            ("animation.lod.keyed.independent.64.0", (64, 61)),
        ],
        |b, &(count, keys)| {
            let mut workload = LodCrowdWorkload::keyed(count, false, 0, keys);
            workload.frame();
            b.iter(|| workload.steady());
        }
    );
    group.finish();
}

instruction_group!(benches, lod_crowd);
criterion_main!(benches);
