use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::time::Instant;

pub fn report<T>(name: &str, mut setup: impl FnMut() -> T, mut run: impl FnMut(&mut T)) {
    if std::env::var("ACACIA_TWEEN_PERF_CASE").is_ok_and(|filter| !name.contains(&filter)) {
        return;
    }
    let mut fixture = setup();
    #[cfg(feature = "measurement")]
    acacia_tween::measurement::take();
    let allocation = measure_memory_operations(|| run(&mut fixture));
    #[cfg(feature = "measurement")]
    eprintln!("stages {name}: {:?}", acacia_tween::measurement::take());
    drop(fixture);
    let mut samples = [0u128; 128];
    for sample in &mut samples {
        let mut fixture = setup();
        let start = Instant::now();
        run(&mut fixture);
        *sample = start.elapsed().as_nanos();
        std::hint::black_box(&fixture);
    }
    samples.sort_unstable();
    println!(
        "{{\"case\":\"{name}\",\"instrumented\":{},\"samples\":128,\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"allocations\":{},\"deallocations\":{},\"allocated_bytes\":{},\"freed_bytes\":{},\"net_bytes\":{},\"peak_live_bytes\":{}}}",
        cfg!(feature = "measurement"),
        samples[64],
        samples[121],
        samples[126],
        allocation.allocations,
        allocation.deallocations,
        allocation.allocated_bytes,
        allocation.deallocated_bytes,
        allocation.allocated_bytes as i64 - allocation.deallocated_bytes as i64,
        allocation.peak_live_bytes
    );
}
