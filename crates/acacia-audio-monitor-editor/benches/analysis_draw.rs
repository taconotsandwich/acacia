use std::hint::black_box;

use acacia_audio_monitor_editor::workloads::analysis::{self, AnalysisWorkload};
use acacia_benchmark_support::{Instructions, criterion_case, record_measurement};
use criterion::Criterion;

fn run(criterion: &mut Criterion<Instructions>) {
    let workload = AnalysisWorkload::fixture();
    let mut group = criterion.benchmark_group("audio-editor.analysis");
    criterion_case!(group, "audio-editor.analysis.draw", |bencher| {
        let text = workload.draw();
        record_measurement("bytes", analysis::text_bytes(&text) as f64);
        bencher.iter(|| black_box(workload.draw()));
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, run);
criterion::criterion_main!(benches);
