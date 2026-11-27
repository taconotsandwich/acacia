use std::path::Path;

use acacia_audio_media_editor::timeline::grain_workload;
use acacia_benchmark_support::{record_measurement, set_case};

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => {
            grain_workload::prepare(Path::new(destination));
        }
        [action, destination] if action == "run" => {
            let result = grain_workload::run(&Path::new(destination).join("cue.wav"), true);
            set_case("audio-editor.timeline.grain-span");
            record_measurement("nanoseconds", result.span.as_nanos() as f64);
            record_measurement("count", result.rendered_frames as f64);
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
