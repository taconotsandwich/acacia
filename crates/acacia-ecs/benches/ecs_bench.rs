use acacia_benchmark_support::BenchmarkSamples;
use criterion::{Criterion, criterion_main};

mod change_benchmarks;
mod dynamic_benchmarks;
mod enable_benchmarks;
mod helpers;
mod query_benchmarks;
mod resource_benchmarks;

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples =
        BenchmarkSamples::require(&["sample-core"]).expect("core sample must be valid before ECS benchmarks run");
    let sample_bias = u32::try_from(samples.workload_seed("sample-core").unwrap() % 997).unwrap();

    change_benchmarks::run(c, sample_bias);
    dynamic_benchmarks::run(c, sample_bias);
    enable_benchmarks::run(c, sample_bias);
    enable_benchmarks::run_activity(c, sample_bias);
    query_benchmarks::run(c, sample_bias);
    resource_benchmarks::run(c, sample_bias);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
