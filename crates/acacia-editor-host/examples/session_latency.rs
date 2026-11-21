use std::{env, fs, path::PathBuf};

use acacia_benchmark_support::{record_context, record_measurement, set_case};
use acacia_editor_host::session_thread::workload::{MINIMUM_HOLD, QUERY_BUDGET, measure};

fn main() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    let command = arguments.next().ok_or("missing command")?;
    if command == "prepare" {
        let root = PathBuf::from(arguments.next().ok_or("missing engine root")?);
        let destination = PathBuf::from(arguments.next().ok_or("missing fixture directory")?);
        if !root.is_dir() || !destination.is_absolute() || destination.exists() {
            return Err(
                "prepare requires an engine root and a fresh absolute fixture directory".into(),
            );
        }
        if arguments.next().is_some() {
            return Err("unexpected preparation argument".into());
        }
        fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
        return Ok(());
    }
    if command != "run" {
        return Err("usage: session_latency prepare ROOT DEST | run DEST".into());
    }
    let directory = PathBuf::from(
        arguments
            .next()
            .ok_or("missing prepared fixture directory")?,
    );
    if arguments.next().is_some() || !directory.is_dir() {
        return Err("run requires a prepared fixture directory".into());
    }
    let mut measurements = measure(directory.join("recent-projects.toml"));
    measurements.latencies.sort_unstable();
    assert_eq!(measurements.latencies.len(), 48);
    record_context(
        "editor-session-query-minimum-hold-nanoseconds",
        &MINIMUM_HOLD.as_nanos().to_string(),
    );
    record_context(
        "editor-session-query-budget-nanoseconds",
        &QUERY_BUDGET.as_nanos().to_string(),
    );
    set_case("editor.session.query-burst.median");
    record_measurement(
        "nanoseconds",
        measurements.latencies[measurements.latencies.len() / 2].as_secs_f64() * 1e9,
    );
    set_case("editor.session.query-burst.max");
    record_measurement(
        "nanoseconds",
        measurements.latencies.last().unwrap().as_secs_f64() * 1e9,
    );
    set_case("editor.session.queued-command.wait");
    record_measurement("nanoseconds", measurements.queued_wait.as_secs_f64() * 1e9);
    set_case("editor.session.queued-command.wait-shortfall");
    record_measurement(
        "nanoseconds",
        (MINIMUM_HOLD / 2)
            .saturating_sub(measurements.queued_wait)
            .as_secs_f64()
            * 1e9,
    );
    Ok(())
}
