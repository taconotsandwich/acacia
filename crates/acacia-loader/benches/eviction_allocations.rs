use acacia_benchmark_support::{MemoryOperations, ThreadCountingAllocator, memory_operations_during};
use acacia_loader::LruPool;
use std::{hint::black_box, mem::size_of};

#[path = "support/eviction_workload.rs"]
mod workload;

use workload::{POOL_SIZES, Workload};

// The timing executable uses the normal allocator, without this instrumentation.
#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn report(case: &str, size: usize, repetition: usize, operations: usize, sample: MemoryOperations) {
    println!(
        "{{\"case\":\"{case}\",\"size\":{size},\"repetition\":{repetition},\"operations\":{operations},\"allocations\":{},\"allocated_bytes\":{},\"deallocations\":{},\"freed_bytes\":{},\"net_bytes\":{},\"pool_inline_bytes\":{}}}",
        sample.allocations,
        sample.allocated_bytes,
        sample.deallocations,
        sample.deallocated_bytes,
        i128::from(sample.allocated_bytes) - i128::from(sample.deallocated_bytes),
        size_of::<LruPool>(),
    );
}

fn main() {
    const ROUNDS: usize = 32;
    for size in POOL_SIZES {
        let workload = Workload::new(size);
        workload.verify();
        for repetition in 0..ROUNDS {
            let (mut pool, sample) = memory_operations_during(|| workload.populate());
            report("cold_insert", size, repetition, size, sample);
            let (_, sample) = memory_operations_during(|| workload.re_reference_reinsert(&mut pool));
            report("churn_first_pass", size, repetition, size * 4, sample);
            let (_, sample) = memory_operations_during(|| black_box(workload.contains_hits(&pool)));
            report("contains_hit", size, repetition, size, sample);
            let (_, sample) = memory_operations_during(|| black_box(workload.contains_misses(&pool)));
            report("contains_miss", size, repetition, size.max(1), sample);
            let (_, sample) = memory_operations_during(|| workload.duplicate_hits(&mut pool));
            report("duplicate_changed_inputs", size, repetition, size, sample);
            let (_, sample) = memory_operations_during(|| workload.re_reference_reinsert(&mut pool));
            report("re_reference_reinsert", size, repetition, size * 4, sample);
            let (evicted, sample) = memory_operations_during(|| pool.evict_to_budget(workload.total_bytes));
            report("at_budget", size, repetition, 1, sample);
            drop(evicted);
            drop(pool);

            for (case, budget) in [("partial", workload.partial_budget), ("full", 0)] {
                let mut pool = workload.populate();
                let (evicted, sample) = memory_operations_during(|| pool.evict_to_budget(budget));
                report(case, size, repetition, 1, sample);
                assert_eq!(evicted, workload.expected_evictions(budget));
            }
        }
    }
}
