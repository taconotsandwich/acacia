use acacia_audio_session_editor::workloads::live_timing::{self, Pace};
use acacia_benchmark_support::{record_measurement, set_case};

fn pacing(case: &str, result: &Pace) {
    assert!(result.requests > 0, "the pacing workload made no requests");
    set_case(case);
    record_measurement(
        "nanoseconds",
        result.elapsed.as_nanos() as f64 / result.requests as f64,
    );
    record_measurement("count", result.requests as f64);
}

fn main() {
    let stalled = live_timing::stalled_peer(true);
    set_case("audio-editor.live.stalled-frame");
    record_measurement("nanoseconds", stalled.frame.as_nanos() as f64);
    set_case("audio-editor.live.stalled-drop");
    record_measurement("nanoseconds", stalled.drop.as_nanos() as f64);
    let inspections = live_timing::inspection_pacing(true);
    pacing("audio-editor.live.pacing-30ms", &inspections.configured);
    pacing("audio-editor.live.pacing-minimum", &inspections.minimum);
}
