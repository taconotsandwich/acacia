fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => {
            acacia_video::workloads::audio_sync_device::prepare(std::path::Path::new(destination))
        }
        [action, _] if action == "run" => acacia_video::workloads::audio_sync_device::run(),
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
