use std::{env, path::PathBuf, time::Instant};

use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_editor_host::startup::workload::prepare_fixture;
use acacia_rendering_editor::startup_workload::{StartupPhase, reach_first_frame};

fn main() -> Result<(), String> {
    // The editor draws its first frame through the rendering package's World
    // View stages and the 3D package's World View.
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_rendering_editor::register(registry);
        acacia_rendering3d_editor::register(registry);
    });
    let mut arguments = env::args_os().skip(1);
    let command = arguments.next().ok_or("missing command")?;
    if command == "prepare" {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || arguments.next().is_some() {
            return Err("prepare requires the engine root and fixture directory".into());
        }
        return prepare_fixture(&destination).map_err(|error| error.to_string());
    }
    if command != "run" {
        return Err("usage: startup_latency prepare ROOT DEST | run DEST".into());
    }
    let directory = PathBuf::from(arguments.next().ok_or("missing prepared fixture directory")?);
    if arguments.next().is_some() || !directory.join("project/test-project.acaprj").is_file() {
        return Err("run requires the prepared startup fixture directory".into());
    }
    let mut initialized = None;
    let mut first_frame = None;
    let started = Instant::now();
    let frame = reach_first_frame(
        &directory.join("project"),
        &directory.join("state"),
        |phase| match phase {
            StartupPhase::Initialized => {
                initialized = Some(started.elapsed());
            }
            StartupPhase::FirstFrame => {
                first_frame = Some(started.elapsed());
            }
        },
    )
    .map_err(|error| error.to_string())?;
    assert!(frame.bytes > 0);
    record_context("gpu-adapter", &frame.adapter_identity);
    set_case("editor.startup.initialize");
    record_measurement(
        "nanoseconds",
        initialized.ok_or("initialization milestone missing")?.as_secs_f64() * 1e9,
    );
    set_case("editor.startup.first-frame");
    record_measurement(
        "nanoseconds",
        first_frame.ok_or("first-frame milestone missing")?.as_secs_f64() * 1e9,
    );
    Ok(())
}
