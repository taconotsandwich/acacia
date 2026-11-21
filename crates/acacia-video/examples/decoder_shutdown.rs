fn main() {
    let measured = acacia_video::stream::shutdown_workload::run(true);
    for (case, elapsed) in [
        "video.shutdown.interruptible",
        "video.shutdown.detached",
        "video.shutdown.failure-races",
    ]
    .into_iter()
    .zip(measured)
    {
        acacia_benchmark_support::set_case(case);
        acacia_benchmark_support::record_measurement("nanoseconds", elapsed.as_nanos() as f64);
    }
}
