use std::time::Duration;

use acacia_audio_codec::stream::io::{IoMeasure, measured};
use acacia_audio_effects::cost::Stopwatch;

fn stopwatch() {
    acacia_benchmark_support::set_case("audio.timer.stopwatch");
    let minimum = Duration::from_millis(2);
    let stopwatch = Stopwatch::start();
    std::thread::sleep(minimum);
    let elapsed = stopwatch.elapsed();
    acacia_benchmark_support::record_measurement("nanoseconds", elapsed.as_secs_f64() * 1e9);
}

fn io_calls() {
    let minimum = Duration::from_millis(2);
    let scope = IoMeasure::start();
    let stopwatch = Stopwatch::start();
    measured(
        || {
            std::thread::sleep(minimum);
            Ok(())
        },
        |_| 0,
    )
    .unwrap();
    std::thread::sleep(minimum);
    let total = stopwatch.elapsed();
    let io = scope.finish();
    let between_calls = total.saturating_sub(io.elapsed);
    assert_eq!(io.calls, 1);

    acacia_benchmark_support::set_case("audio.timer.io-call");
    acacia_benchmark_support::record_measurement("nanoseconds", io.elapsed.as_secs_f64() * 1e9);
    acacia_benchmark_support::set_case("audio.timer.between-calls");
    acacia_benchmark_support::record_measurement("nanoseconds", between_calls.as_secs_f64() * 1e9);
}

fn main() {
    stopwatch();
    io_calls();
}
