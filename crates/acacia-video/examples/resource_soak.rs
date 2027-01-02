use std::path::Path;

#[global_allocator]
static ALLOCATOR: acacia_video::workloads::MeasuringAllocator = acacia_video::workloads::MeasuringAllocator;

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => {
            std::fs::create_dir_all(destination).unwrap();
            std::fs::write(
                Path::new(destination).join("resource.webm"),
                include_bytes!("../src/decode/fixtures/stereo_audio.webm"),
            )
            .unwrap();
        }
        [action, _] if action == "run" => {
            acacia_video::workloads::resources::churn_probe(true);
            acacia_video::workloads::resources::loop_probe(true);
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
