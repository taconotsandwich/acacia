use acacia_audio_device::output::workload::instrument_output_deadlines;
use acacia_benchmark_support::{record_context, record_measurement, set_case};

fn main() {
    for cycle in instrument_output_deadlines() {
        record_context("audio-device-output-format", &format!("{:?}", cycle.format));
        record_context(
            "audio-device-requested-buffer-frames",
            &cycle.requested_buffer_frames.to_string(),
        );
        record_context("audio-device-sample-rate", &cycle.sample_rate.to_string());
        record_context(
            "audio-device-command-lead-limit-nanoseconds",
            &cycle.two_buffer_limit_nanoseconds().to_string(),
        );
        set_case("audio.device.command-lead");
        record_measurement("nanoseconds", cycle.command_lead_nanoseconds());
        set_case("audio.device.command-lead-samples");
        record_measurement("count", cycle.command_lead_samples as f64);
        set_case("audio.device.deadline-misses");
        record_measurement("count", cycle.diagnostics.callback_deadline_misses as f64);
        set_case("audio.device.underrun-frames");
        record_measurement("count", cycle.diagnostics.output_underrun_frames as f64);
    }
}
