mod input;
mod output;
mod shared;
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let kind = std::env::var("ACACIA_BENCH_TARGET").expect("registry target is required");
    match args.as_slice() {
        [action, root, destination] if action == "prepare" => {
            let root = std::path::Path::new(root);
            let destination = std::path::Path::new(destination);
            match kind.as_str() {
                "web-audio-output" => output::prepare(root, destination),
                "web-audio-input" => input::prepare(root, destination),
                _ => panic!("unknown browser audio target"),
            }
        }
        [action, destination] if action == "run" => {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap();
            let destination = std::path::Path::new(destination);
            match kind.as_str() {
                "web-audio-output" => output::execute(&root, destination, true),
                "web-audio-input" => input::execute(&root, destination, true),
                _ => panic!("unknown browser audio target"),
            }
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}
