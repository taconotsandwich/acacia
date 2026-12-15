#[cfg(unix)]
fn main() -> Result<(), String> {
    use acacia_benchmark_support::{record_measurement, set_case};
    use acacia_editor_play::ipc_backend::workloads::{self, Case};
    use std::path::Path;
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    match arguments.as_slice() {
        [action, _root, destination] if action == "prepare" => {
            workloads::prepare(Path::new(destination)).map_err(|error| error.to_string())
        }
        [action, destination] if action == "run" => {
            for (case, workload) in [
                ("editor.ipc.cancel-answer", Case::Cancellation),
                ("editor.ipc.descendant-deadline", Case::DescendantDeadline),
                ("editor.ipc.blocked-write", Case::BlockedWrite),
                ("editor.ipc.crashed-descendant", Case::CrashedDescendant),
                ("editor.ipc.inspection-deadline", Case::InspectionDeadline),
                ("editor.ipc.snapshot-deadline", Case::SnapshotDeadline),
            ] {
                let elapsed = workloads::run(Path::new(destination), workload, true);
                set_case(case);
                record_measurement("nanoseconds", elapsed.as_nanos() as f64);
            }
            Ok(())
        }
        _ => Err("usage: ipc_latency prepare ROOT DEST | run DEST".to_owned()),
    }
}

#[cfg(not(unix))]
fn main() -> Result<(), String> {
    Err("IPC shell-fixture latency requires a Unix host".to_owned())
}
