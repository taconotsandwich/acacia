use std::path::Path;

use acacia_audio_event::codec_seek_workload;
use acacia_benchmark_support::{record_measurement, set_case};

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => {
            codec_seek_workload::prepare(Path::new(destination));
        }
        [action, destination] if action == "run" => {
            for measurement in codec_seek_workload::execute(Path::new(destination), true) {
                let prefix = format!(
                    "audio.codec-seek.{}.{}",
                    measurement.rate, measurement.channels
                );
                set_case(&format!("{prefix}.seek"));
                record_measurement("nanoseconds", measurement.seek.as_nanos() as f64);
                set_case(&format!("{prefix}.callback-gap"));
                record_measurement("nanoseconds", measurement.callback_gap.as_nanos() as f64);
                set_case(&format!("{prefix}.missing-frames"));
                record_measurement("count", measurement.missing_frames as f64);
            }
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
