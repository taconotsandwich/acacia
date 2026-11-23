use super::plan_storage_bytes;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use realfft::RealFftPlanner;

#[test]
fn fft_plan_storage_bounds_include_planners_tables_and_preparation_overlap() {
    for exponent in 0..=16 {
        let length = 1 << exponent;
        for directions in [1, 2] {
            let mut plans = None;
            let operations = measure_memory_operations(|| {
                let mut planner = RealFftPlanner::<f32>::new();
                let forward = planner.plan_fft_forward(length);
                let inverse = (directions == 2).then(|| planner.plan_fft_inverse(length));
                plans = Some((forward, inverse));
            });
            assert!(
                operations.allocated_bytes
                    <= plan_storage_bytes(length, directions).unwrap() as u64,
                "{length} frames/{directions} directions: {operations:?}"
            );
            drop(plans);
        }
    }
}

#[test]
fn fft_plan_storage_rejects_unsupported_or_overflowing_lengths_without_allocation() {
    let operations = measure_memory_operations(|| {
        for (length, directions) in [(0, 1), (3, 1), (1, 0), (1, 3), (1 << (usize::BITS - 1), 2)] {
            assert!(plan_storage_bytes(length, directions).is_err());
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}
