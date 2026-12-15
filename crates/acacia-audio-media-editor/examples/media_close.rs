use std::path::Path;

use acacia_audio_media_editor::media::{input, midi};
use acacia_benchmark_support::{record_measurement, set_case};

fn main() -> Result<(), String> {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    match arguments.as_slice() {
        [action, _root, destination] if action == "prepare" => {
            midi::close_workload::prepare(Path::new(destination)).map_err(|error| error.to_string())
        }
        [action, destination] if action == "run" => {
            let destination = Path::new(destination);
            let closing = midi::close_workload::long_release(destination, true);
            set_case("audio-editor.media.midi-long-release-close");
            record_measurement("nanoseconds", closing.as_nanos() as f64);
            let dropping = midi::close_workload::sampler_worker(destination, true);
            set_case("audio-editor.media.midi-worker-drop");
            record_measurement("nanoseconds", dropping.as_nanos() as f64);
            let dropping = input::close_workload::run(true);
            set_case("audio-editor.media.input-worker-drop");
            record_measurement("nanoseconds", dropping.as_nanos() as f64);
            Ok(())
        }
        _ => Err("usage: media_close prepare ROOT DEST | run DEST".to_owned()),
    }
}
