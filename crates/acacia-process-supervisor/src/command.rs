use crate::{display_output, BoundedPipeCapture, ProcessContainment};
use std::{
    process::{Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const DESCENDANT_EXIT_GRACE: Duration = Duration::from_millis(250);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct CapturedOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub fn run_bounded(
    command: &mut Command,
    description: &str,
    timeout: Duration,
) -> Result<CapturedOutput, String> {
    if timeout.is_zero() {
        return Err(format!("{description}: timeout must be greater than zero"));
    }
    BoundedPipeCapture::configure(command);
    let started = Instant::now();
    let (mut child, containment) =
        ProcessContainment::spawn(command).map_err(|error| format!("{description}: {error}"))?;
    let mut capture = match BoundedPipeCapture::attach(&mut child, description) {
        Ok(capture) => capture,
        Err(error) => {
            let cleanup = terminate_and_reap(&mut child, &containment, description);
            return Err(format!("{error}; cleanup: {}", cleanup_detail(&cleanup)));
        }
    };

    loop {
        if let Some(detail) = capture.poll_issue(description) {
            return Err(terminate_after_capture_failure(
                &mut child,
                &containment,
                capture,
                description,
                &detail,
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let descendant_failure =
                    contain_descendants_after_root_exit(&containment, description);
                let finished = capture.finish(description);
                let mut failures = Vec::new();
                if let Some(failure) = descendant_failure {
                    failures.push(failure);
                }
                failures.extend(finished.issues);
                if !failures.is_empty() {
                    return Err(format!(
                        "{}; stdout: {}; stderr: {}",
                        failures.join("; "),
                        display_output(&finished.stdout),
                        display_output(&finished.stderr)
                    ));
                }
                return Ok(CapturedOutput {
                    status,
                    stdout: finished.stdout,
                    stderr: finished.stderr,
                });
            }
            Ok(None) if started.elapsed() < timeout => {
                thread::sleep(POLL_INTERVAL.min(timeout.saturating_sub(started.elapsed())));
            }
            Ok(None) => {
                let containment_failures =
                    terminate_and_reap(&mut child, &containment, description);
                let finished = capture.finish(description);
                let containment = if containment_failures.is_empty() {
                    String::new()
                } else {
                    format!("; {}", containment_failures.join("; "))
                };
                let capture = finished.issue_suffix();
                return Err(format!(
                    "{description} timed out after {} ms{containment}{capture}; stdout: {}; \
                     stderr: {}",
                    timeout.as_millis(),
                    display_output(&finished.stdout),
                    display_output(&finished.stderr)
                ));
            }
            Err(error) => {
                let cleanup = terminate_and_reap(&mut child, &containment, description);
                let finished = capture.finish(description);
                return Err(format!(
                    "{description}: query child status: {error}; cleanup: {};{} stdout: {}; \
                     stderr: {}",
                    cleanup_detail(&cleanup),
                    finished.issue_suffix(),
                    display_output(&finished.stdout),
                    display_output(&finished.stderr)
                ));
            }
        }
    }
}

fn terminate_after_capture_failure(
    child: &mut std::process::Child,
    containment: &ProcessContainment,
    capture: BoundedPipeCapture,
    description: &str,
    detail: &str,
) -> String {
    let cleanup = terminate_and_reap(child, containment, description);
    let finished = capture.finish(description);
    format!(
        "{detail}; cleanup: {};{} stdout: {}; stderr: {}",
        cleanup_detail(&cleanup),
        finished.issue_suffix_except(detail),
        display_output(&finished.stdout),
        display_output(&finished.stderr)
    )
}

fn contain_descendants_after_root_exit(
    containment: &ProcessContainment,
    description: &str,
) -> Option<String> {
    if wait_for_containment_empty(containment, DESCENDANT_EXIT_GRACE).is_ok() {
        return None;
    }
    let terminate = containment.terminate();
    let drained = wait_for_containment_empty(containment, CLEANUP_TIMEOUT);
    Some(format!(
        "{description}: root exited while descendant processes remained; \
         forced containment termination={terminate:?}; containment-drain={drained:?}"
    ))
}

fn terminate_and_reap(
    child: &mut std::process::Child,
    containment: &ProcessContainment,
    description: &str,
) -> Vec<String> {
    let mut failures = Vec::new();
    if let Err(error) = containment.terminate() {
        failures.push(format!("terminate process containment: {error}"));
    }
    if let Err(error) = child.kill() {
        failures.push(format!("force-kill root: {error}"));
    }
    let deadline = Instant::now() + CLEANUP_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(None) => {
                failures.push(format!(
                    "{description}: root did not reap within {CLEANUP_TIMEOUT:?}"
                ));
                break;
            }
            Err(error) => {
                failures.push(format!("{description}: reap root: {error}"));
                break;
            }
        }
    }
    if let Err(error) = wait_for_containment_empty(containment, CLEANUP_TIMEOUT) {
        failures.push(format!("{description}: {error}"));
    }
    failures
}

fn wait_for_containment_empty(
    containment: &ProcessContainment,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        match containment.is_empty() {
            Ok(true) => return Ok(()),
            Ok(false) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(false) => {
                return Err(format!(
                    "process containment did not empty within {timeout:?}"
                ))
            }
            Err(error) => return Err(format!("inspect process containment: {error}")),
        }
    }
}

fn cleanup_detail(failures: &[String]) -> String {
    if failures.is_empty() {
        "complete".to_owned()
    } else {
        failures.join("; ")
    }
}

#[cfg(test)]
#[path = "tests/command.rs"]
mod tests;
