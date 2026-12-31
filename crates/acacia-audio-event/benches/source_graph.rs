use std::hint::black_box;

use acacia_benchmark_support::{Instructions, criterion_case};
use criterion::{Bencher, Criterion, criterion_main};

#[path = "../src/tests/source_graph_cost.rs"]
mod workload;

fn measure(bencher: &mut Bencher<'_, Instructions>, configuration: workload::Configuration) {
    let mut prepared = workload::prepare(configuration);
    for _ in 0..workload::WARMUP_BLOCKS {
        black_box(prepared.callback());
    }
    bencher.iter(|| {
        for _ in 0..workload::MEASURED_BLOCKS {
            black_box(prepared.callback());
        }
    });
}

fn benchmark_suite(criterion: &mut Criterion<Instructions>) {
    let mut group = criterion.benchmark_group("audio-source-graph");
    criterion_case!(group, "audio.source-graph.1.processed", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[0]
    ));
    criterion_case!(group, "audio.source-graph.2.processed", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[1]
    ));
    criterion_case!(group, "audio.source-graph.12.processed", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[2]
    ));
    criterion_case!(group, "audio.source-graph.64.processed", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[3]
    ));
    criterion_case!(group, "audio.source-graph.64.unprocessed", |bencher| {
        measure(bencher, workload::CONFIGURATIONS[4])
    });
    criterion_case!(group, "audio.source-graph.1.resampled", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[5]
    ));
    criterion_case!(group, "audio.source-graph.2.resampled", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[6]
    ));
    criterion_case!(group, "audio.source-graph.1.modulated", |bencher| measure(
        bencher,
        workload::CONFIGURATIONS[7]
    ));
    let mut matrix = workload::identity_matrix();
    criterion_case!(group, "audio.source-graph.64.identity-matrix", |bencher| {
        bencher.iter(|| {
            for _ in 0..workload::MEASURED_BLOCKS * 4 * 2 {
                black_box(matrix.process());
            }
        });
    });
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
