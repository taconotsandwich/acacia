#[path = "../../tests/support/wait.rs"]
mod workloads;

mod input;
mod output;
mod shared;
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, root, destination, kind] if action == "prepare" => {
            let root = std::path::Path::new(root);
            let destination = std::path::Path::new(destination);
            match kind.as_str() {
                "output" => output::prepare(root, destination),
                "input" => input::prepare(root, destination),
                _ => panic!("unknown browser audio workload: {kind}"),
            }
        }
        [action, destination, kind] if action == "run" => {
            let root = std::path::PathBuf::from(
                std::env::var_os("ACACIA_BENCH_WORKSPACE")
                    .expect("ACACIA_BENCH_WORKSPACE is required for prepared browser audio"),
            );
            let destination = std::path::Path::new(destination);
            match kind.as_str() {
                "output" => output::execute(&root, destination, true),
                "input" => input::execute(&root, destination, true),
                _ => panic!("unknown browser audio workload: {kind}"),
            }
        }
        _ => panic!("expected prepare ROOT DEST output|input or run DEST output|input"),
    }
}
