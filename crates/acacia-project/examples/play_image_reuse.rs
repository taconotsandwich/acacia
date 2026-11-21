use acacia_benchmark_support::{record_measurement, set_case};
use acacia_project::native_plugins::play_image::benchmarks::{
    isolate, prepared::Prepared, snapshot, use_source,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    let arguments: Vec<_> = env::args().skip(1).collect();
    match arguments.as_slice() {
        [command, workspace, destination] if command == "prepare" => {
            let destination = Path::new(destination);
            let host = snapshot::prepare(Path::new(workspace), destination).unwrap();
            let home = tempfile::tempdir_in(destination).unwrap();
            child(&host, "prepare-home", destination, home.path());
        }
        [command, destination] if command == "run" => {
            let output = PathBuf::from(
                env::var_os("ACACIA_BENCH_OUTPUT").expect("run through just bench run"),
            );
            let destination = Path::new(destination);
            let host = snapshot::retained_host(destination).unwrap();
            let home = tempfile::tempdir_in(output.parent().unwrap()).unwrap();
            child(&host, "run-home", destination, home.path());
        }
        [command, destination, home] if command == "prepare-home" => {
            use_source(&Path::new(destination).join("engine")).unwrap();
            Prepared::prepare(Path::new(destination), Path::new(home));
        }
        [command, destination, home] if command == "run-home" => {
            use_source(&Path::new(destination).join("engine")).unwrap();
            let destination = Path::new(destination);
            let prepared = Prepared::load(destination).unwrap();
            if let Err(reason) = prepared.require_source() {
                eprintln!("ACACIA_BENCH_UNAVAILABLE:engine-build-source\n{reason}");
                std::process::exit(2);
            }
            let measured = prepared.run(destination, Path::new(home));
            for (case, build) in ["build.play-image.first", "build.play-image.reuse"]
                .into_iter()
                .zip(&measured)
            {
                set_case(case);
                record_measurement("nanoseconds", build.nanoseconds.unwrap() as f64);
            }
            let output = PathBuf::from(env::var_os("ACACIA_BENCH_OUTPUT").unwrap());
            fs::write(
                output.with_extension("play-image.json"),
                serde_json::to_vec_pretty(&serde_json::json!({
                    "source_sha256": prepared.source_digest(),
                    "builds": measured,
                }))
                .unwrap(),
            )
            .unwrap();
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}

fn child(host: &Path, action: &str, destination: &Path, home: &Path) {
    let mut command = Command::new(host);
    command.arg(action).arg(destination).arg(home);
    isolate(&mut command, home);
    let status = command.status().unwrap();
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
}
