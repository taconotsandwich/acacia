use std::path::Path;

use acacia_audio_event as runtime_api;
#[path = "../benches/support/realtime.rs"]
mod workload;

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => {
            workload::prepare(Path::new(destination));
        }
        [action, destination] if action == "run" => {
            let prepared = std::env::var_os("ACACIA_BENCH_FIXTURE")
                .expect("the realtime audio fixture must be prepared");
            assert_eq!(Path::new(&prepared), Path::new(destination));
            workload::run(true);
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
