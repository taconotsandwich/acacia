use acacia_process_supervisor::BoundedPipeCapture;
use std::{
    path::Path,
    process::ExitStatus,
    thread,
    time::{Duration, Instant},
};

use crate::{ScenarioProcessId, ScenarioProcessRegistry, bounded_file::read_bounded_nofollow_regular_file};

const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(10);
const DESCENDANT_EXIT_GRACE: Duration = Duration::from_millis(250);

pub(in crate::scenario) fn wait_for_worker_exit(
    processes: &mut ScenarioProcessRegistry,
    process: ScenarioProcessId,
    capture: &mut BoundedPipeCapture,
    description: &str,
    timeout: Duration,
) -> Result<ExitStatus, String> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("scenario process timeout {timeout:?} is too large"))?;
    loop {
        if let Some(error) = capture.poll_issue(description) {
            return Err(error);
        }
        if processes.root_has_exited(process)? {
            let status = processes.wait_for_exit(process, Duration::from_secs(1))?;
            if !wait_for_containment_empty(processes, process, DESCENDANT_EXIT_GRACE)? {
                return Err(format!(
                    "{description}: worker root exited (success={}, status={status}) while \
                     descendant processes remained after {DESCENDANT_EXIT_GRACE:?}; forced \
                     containment termination is required",
                    status.success()
                ));
            }
            return Ok(status);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(format!(
                "{description}: scenario process did not exit within {timeout:?}"
            ));
        }
        thread::sleep(PROCESS_POLL_INTERVAL.min(deadline.duration_since(now)));
    }
}

fn wait_for_containment_empty(
    processes: &ScenarioProcessRegistry,
    process: ScenarioProcessId,
    timeout: Duration,
) -> Result<bool, String> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("scenario process drain grace {timeout:?} is too large"))?;
    loop {
        if processes.containment_is_empty(process)? {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        thread::sleep(PROCESS_POLL_INTERVAL.min(deadline.duration_since(now)));
    }
}

pub(in crate::scenario) fn drain_worker_processes(processes: &mut ScenarioProcessRegistry) -> Result<(), String> {
    let termination = processes.terminate_all();
    let reaping = processes.reap_all();
    let mut failures = termination
        .failures
        .into_iter()
        .chain(reaping.failures)
        .map(|failure| format!("{}: {}", failure.resource, failure.message))
        .collect::<Vec<_>>();
    if !processes.all_reaped() {
        failures.push("scenario process containment did not fully drain".to_owned());
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

pub(in crate::scenario) fn path_entry_exists(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("inspect path entry `{}`: {error}", path.display())),
    }
}

pub(in crate::scenario) fn read_bounded_regular_file(path: &Path, limit: u64, label: &str) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(path, label, limit, None).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../tests/scenario/process_observation/mod.rs"]
mod tests;
