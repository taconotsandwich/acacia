use std::{
    process::{Command, Stdio},
    time::Duration,
};

use super::super::super::ScenarioProcessRegistry;

const HELPER_TIMEOUT: Duration = Duration::from_secs(60);

pub(super) fn require_contained_helper_passes(exact_test: &str, marker_name: &str, contract: &str) {
    let mut command = Command::new(std::env::current_exe().expect("test executable must resolve"));
    command
        .args([
            "--exact",
            exact_test,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(marker_name, "1")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let mut processes = ScenarioProcessRegistry::default();
    let process = processes
        .spawn(contract, &mut command)
        .expect("honest-red helper must spawn in scenario process containment");
    let status = processes
        .wait_for_exit(process, HELPER_TIMEOUT)
        .expect("honest-red helper must exit within its timeout");
    let terminate = processes.terminate_all();
    let reap = processes.reap_all();

    assert!(
        terminate.failures.is_empty(),
        "{contract} helper termination failed: {:?}",
        terminate.failures
    );
    assert!(
        reap.failures.is_empty(),
        "{contract} helper reaping failed: {:?}",
        reap.failures
    );
    assert!(
        processes.all_reaped(),
        "{contract} helper process tree must be fully reaped"
    );
    assert!(
        status.success(),
        "{contract} remains an honest product red in its contained helper ({status})"
    );
}

pub(super) fn require_helper_marker(marker_name: &str) {
    assert_eq!(
        std::env::var_os(marker_name).as_deref(),
        Some(std::ffi::OsStr::new("1")),
        "contained helper requires its parent-owned marker"
    );
}
