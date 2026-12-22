#[cfg(not(target_arch = "wasm32"))]
use std::hint::black_box;

#[cfg(not(target_arch = "wasm32"))]
use criterion::{Criterion, criterion_main};

#[cfg(not(target_arch = "wasm32"))]
#[path = "support/script_session.rs"]
mod script_session;

#[cfg(not(target_arch = "wasm32"))]
use script_session::{ENTITY_COUNT, ScriptSession};

/// Divides `ENTITY_COUNT`, so the changed range never wraps.
#[cfg(not(target_arch = "wasm32"))]
const CHANGED_PER_TICK: usize = 32;

#[cfg(not(target_arch = "wasm32"))]
fn bench_large_sparse_replication(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before network benchmarks run");
    let sample_seed = samples.workload_seed("sample-core").unwrap();

    let mut session = ScriptSession::connect(sample_seed);
    session.assert_change_reaches_client(0..CHANGED_PER_TICK);

    let mut first = CHANGED_PER_TICK;
    acacia_benchmark_support::criterion_case!(c, "network.replication-sparse.16k-entities-32-changed", |b| {
        b.iter(|| {
            session.change_and_tick(first..first + CHANGED_PER_TICK);
            black_box(session.client_generation(first));
            first = (first + CHANGED_PER_TICK) % ENTITY_COUNT;
        });
    },);
}

#[cfg(not(target_arch = "wasm32"))]
acacia_benchmark_support::instruction_group!(benches, bench_large_sparse_replication);
#[cfg(not(target_arch = "wasm32"))]
criterion_main!(benches);

#[cfg(target_arch = "wasm32")]
fn main() {}
