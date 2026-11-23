use crate as runtime_api;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[path = "../../../../benches/support/realtime.rs"]
mod workload;

#[test]
fn two_hundred_mixed_plays_with_sixty_four_voices_and_eight_effects() {
    workload::run_with_matrix(false, false, assert_no_memory_operations);
}

#[test]
fn two_hundred_mixed_plays_with_sixty_four_voices_and_eight_effects_and_default_matrices() {
    workload::run_with_matrix(false, true, assert_no_memory_operations);
}

fn assert_no_memory_operations(render: &mut dyn FnMut()) {
    let operations = measure_memory_operations(render);
    assert_eq!(operations.allocations, 0, "callback allocated");
    assert_eq!(operations.deallocations, 0, "callback deallocated");
}
