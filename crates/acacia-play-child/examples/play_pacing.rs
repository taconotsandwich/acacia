fn main() {
    let elapsed = acacia_play_child::workloads::play_loop::run(true);
    acacia_benchmark_support::set_case("play.pacing.three-frames-100hz");
    acacia_benchmark_support::record_measurement("nanoseconds", elapsed.as_secs_f64() * 1e9);
}
