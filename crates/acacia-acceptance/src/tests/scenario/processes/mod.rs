use std::{
    process::{Command, Stdio},
    time::Duration,
};

use super::*;

const HELPER_ROLE_ENV: &str = "ACACIA_ACCEPTANCE_PROCESS_STATUS_HELPER";
const HELPER_TEST: &str = "scenario::processes::tests::scenario_process_status_helper";

#[test]
fn wait_for_exit_returns_and_retains_exact_nonzero_status() {
    let mut registry = ScenarioProcessRegistry::default();
    let mut command = helper_command("exit-23");
    let id = registry.spawn("nonzero", &mut command).unwrap();

    let status = registry.wait_for_exit(id, Duration::from_secs(5)).unwrap();

    assert_eq!(status.code(), Some(23));
    assert_eq!(
        registry.wait_for_exit(id, Duration::from_secs(1)).unwrap(),
        status
    );
    let (termination, reap) = cleanup(&mut registry);
    assert!(termination.failures.is_empty(), "{termination:?}");
    assert!(reap.failures.is_empty(), "{reap:?}");
    assert!(
        reap.observations
            .iter()
            .any(|observation| observation.detail.contains(&status.to_string()))
    );
    assert!(registry.all_reaped());
}

#[test]
fn wait_for_exit_times_out_without_killing_before_teardown() {
    let mut registry = ScenarioProcessRegistry::default();
    let mut command = helper_command("sleep");
    let id = registry.spawn("sleeping", &mut command).unwrap();
    let measurement = acacia_benchmark_support::MeasurementTimer::start();

    let error = registry
        .wait_for_exit(id, Duration::from_millis(25))
        .unwrap_err();

    assert!(error.contains("did not exit within"));
    measurement.finish("acceptance.process.wait-timeout");
    assert!(!registry.root_has_exited(id).unwrap());
    let (termination, reap) = cleanup(&mut registry);
    assert!(termination.failures.is_empty(), "{termination:?}");
    assert!(reap.failures.is_empty(), "{reap:?}");
    assert!(registry.all_reaped());
}

#[test]
fn wait_for_exit_rejects_unknown_process_identifier() {
    let mut registry = ScenarioProcessRegistry::default();

    let error = registry
        .wait_for_exit(ScenarioProcessId(0), Duration::from_secs(1))
        .unwrap_err();

    assert!(error.contains("unknown scenario process identifier 0"));
}

#[test]
fn wait_for_exit_rejects_zero_timeout() {
    let mut registry = ScenarioProcessRegistry::default();

    let error = registry
        .wait_for_exit(ScenarioProcessId(0), Duration::ZERO)
        .unwrap_err();

    assert!(error.contains("timeout must be greater than zero"));
}

#[test]
fn wait_for_exit_rejects_overflowing_deadline() {
    let mut registry = ScenarioProcessRegistry::default();

    let error = registry
        .wait_for_exit(ScenarioProcessId(0), Duration::MAX)
        .unwrap_err();

    assert!(error.contains("timeout"));
    assert!(error.contains("too large"));
}

#[test]
#[ignore = "subprocess helper"]
fn scenario_process_status_helper() {
    match std::env::var(HELPER_ROLE_ENV).as_deref() {
        Ok("exit-23") => std::process::exit(23),
        Ok("sleep") => std::thread::sleep(Duration::from_secs(60)),
        Ok(role) => panic!("unknown process status helper role `{role}`"),
        Err(error) => panic!("process status helper role is missing: {error}"),
    }
}

fn helper_command(role: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", HELPER_TEST, "--ignored", "--nocapture"])
        .env(HELPER_ROLE_ENV, role)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

fn cleanup(
    registry: &mut ScenarioProcessRegistry,
) -> (ResourceCleanupReport, ResourceCleanupReport) {
    let termination = registry.terminate_all();
    let reap = registry.reap_all();
    (termination, reap)
}
