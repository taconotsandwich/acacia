#[cfg(unix)]
use acacia_editor_protocol::control::{ControlGuard, spawn};

#[cfg(unix)]
#[path = "../../acacia-editor-protocol/benches/support/control_shutdown.rs"]
mod workload;

#[cfg(unix)]
fn main() {
    let prepared = workload::PendingShutdown::new();
    let mut elapsed = std::time::Duration::ZERO;
    prepared.finish(|guard| {
        let started = std::time::Instant::now();
        drop(guard);
        elapsed = started.elapsed();
    });
    acacia_benchmark_support::set_case("editor.control.shutdown");
    acacia_benchmark_support::record_measurement("nanoseconds", elapsed.as_nanos() as f64);
}

#[cfg(not(unix))]
fn main() {
    eprintln!("ACACIA_BENCH_UNAVAILABLE:unix");
    std::process::exit(2);
}
