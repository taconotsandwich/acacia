#[path = "../tests/support/wait.rs"]
mod workloads;

#[path = "support/midi_output.rs"]
mod workload;

use acacia_benchmark_support::{record_context, record_measurement, set_case};

fn main() {
    let measured = workload::run(true);
    record_context("audio-midi-output-format", &measured.output_format);
    record_context(
        "audio-midi-output-sample-rate",
        &measured.sample_rate.to_string(),
    );
    record_context("audio-midi-output-polyphony", &measured.notes.to_string());
    set_case("audio.midi-output.observation-span");
    record_measurement(
        "nanoseconds",
        measured.elapsed.expect("timed soak").as_nanos() as f64,
    );
    set_case("audio.midi-output.position-duration");
    record_measurement(
        "nanoseconds",
        measured.position_frames as f64 / f64::from(measured.sample_rate) * 1e9,
    );
    set_case("audio.midi-output.underrun-frames");
    record_measurement("count", measured.underrun_frames as f64);
    set_case("audio.midi-output.starvations");
    record_measurement("count", measured.starvations as f64);
}
