use std::hint::black_box;

use acacia_audio_monitor_editor::workloads::live_profiler::{self, ProfilerWorkload};
use acacia_benchmark_support::{Instructions, criterion_case, record_measurement};
use criterion::Criterion;

fn run(criterion: &mut Criterion<Instructions>) {
    let mut workload = ProfilerWorkload::fixture();
    let answer = workload.inspect();
    let snapshot = live_profiler::decode(&answer);
    assert_eq!(snapshot.voices.len(), live_profiler::VOICES);
    let (view, now) = live_profiler::view(snapshot);
    let mut group = criterion.benchmark_group("audio-editor.profiler");
    criterion_case!(group, "audio-editor.profiler.inspect", |bencher| {
        record_measurement("bytes", answer.len() as f64);
        bencher.iter(|| black_box(workload.inspect()));
    });
    criterion_case!(group, "audio-editor.profiler.decode", |bencher| {
        bencher.iter(|| black_box(live_profiler::decode(black_box(&answer))));
    });
    criterion_case!(group, "audio-editor.profiler.draw", |bencher| {
        let text = live_profiler::draw(&view, now);
        record_measurement("bytes", live_profiler::text_bytes(&text) as f64);
        bencher.iter(|| black_box(live_profiler::draw(&view, now)));
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, run);
criterion::criterion_main!(benches);
