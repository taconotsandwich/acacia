use criterion::{BatchSize, BenchmarkId, Criterion, criterion_main};
use std::{hint::black_box, time::Duration};

#[path = "support/eviction_workload.rs"]
mod workload;
use workload::{POOL_SIZES, Workload};

fn eviction(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut group = c.benchmark_group("eviction");
    group.sample_size(100);
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    for size in POOL_SIZES {
        let workload = Workload::new(size);
        workload.verify();

        // Only this case includes pool construction/insertion. Drop is excluded.
        group.bench_function(BenchmarkId::new("cold_insert", size), |b| {
            b.iter_batched(
                || (),
                |()| black_box(workload.populate()),
                BatchSize::NumIterations(64),
            );
        });
        let mut pool = workload.populate();
        workload.re_reference_reinsert(&mut pool);
        group.bench_function(BenchmarkId::new("contains_hit", size), |b| {
            b.iter(|| black_box(workload.contains_hits(black_box(&pool))));
        });
        group.bench_function(BenchmarkId::new("contains_miss", size), |b| {
            b.iter(|| black_box(workload.contains_misses(black_box(&pool))));
        });
        group.bench_function(BenchmarkId::new("duplicate_changed_inputs", size), |b| {
            b.iter(|| workload.duplicate_hits(black_box(&mut pool)));
        });
        group.bench_function(BenchmarkId::new("re_reference_reinsert", size), |b| {
            b.iter(|| workload.re_reference_reinsert(black_box(&mut pool)));
        });
        group.bench_function(BenchmarkId::new("at_budget", size), |b| {
            b.iter(|| black_box(pool.evict_to_budget(black_box(workload.total_bytes))));
        });
        for (name, budget) in [("partial", workload.partial_budget), ("full", 0)] {
            group.bench_function(BenchmarkId::new(name, size), |b| {
                // Refill, pool teardown, and returned Vec teardown are not timed.
                // Fixed batches bound memory and amortize the timer for tiny pools.
                b.iter_batched_ref(
                    || workload.populate(),
                    |pool| black_box(pool.evict_to_budget(black_box(budget))),
                    BatchSize::NumIterations(64),
                );
            });
        }
    }
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, eviction);
criterion_main!(benches);
