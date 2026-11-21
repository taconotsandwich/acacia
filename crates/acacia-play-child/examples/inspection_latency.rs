#[cfg(unix)]
use acacia_play_child as runtime_api;
#[cfg(unix)]
#[cfg_attr(
    test,
    expect(
        dead_code,
        reason = "the shared fixture also defines unit-test launch helpers"
    )
)]
#[path = "support/inspection.rs"]
mod fixture;

#[cfg(unix)]
fn main() -> Result<(), String> {
    use acacia_benchmark_support::{record_measurement, set_case};
    use std::path::Path;
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    match arguments.as_slice() {
        [action] if action == "child" => {
            fixture::serve_child(std::io::stdout());
            Ok(())
        }
        [action, _root, destination] if action == "prepare" => fixture::prepare(
            Path::new(destination),
            &std::env::current_exe().map_err(|error| error.to_string())?,
        ),
        [action, destination] if action == "run" => {
            let script = fixture::validated_script(Path::new(destination));
            let project = tempfile::tempdir().map_err(|error| error.to_string())?;
            let (backend, session) = fixture::entered_with_script(project.path(), &script);
            let elapsed = fixture::deadline(backend, session, true);
            set_case("editor.play-child.inspection-deadline");
            record_measurement("nanoseconds", elapsed.as_nanos() as f64);
            Ok(())
        }
        _ => Err("usage: inspection_latency prepare ROOT DEST | run DEST".to_owned()),
    }
}

#[cfg(not(unix))]
fn main() -> Result<(), String> {
    Err("inspection fixture launcher requires a Unix host".to_owned())
}
