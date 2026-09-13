use acacia_benchmark_support::BenchmarkSamples;
use criterion::{criterion_group, criterion_main, Criterion};

mod change_benchmarks;
mod dynamic_benchmarks;
mod helpers;
mod query_benchmarks;

fn benchmark_suite(c: &mut Criterion) {
    let samples = BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before ECS benchmarks run");
    let sample_bias = u32::try_from(samples.workload_seed("sample-core").unwrap() % 997).unwrap();

    change_benchmarks::run(c, sample_bias);
    dynamic_benchmarks::run(c, sample_bias);
    query_benchmarks::run(c, sample_bias);
}

criterion_group!(benches, benchmark_suite);
criterion_main!(benches);
