use std::{
    fs::{self, File},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{ScenarioProcessRegistry, unique_feature_directory};

const HELPER_TIMEOUT: Duration = Duration::from_secs(60);
const VERIFY_PROCESS_TOKEN_ENV: &str = "ACACIA_VERIFY_PROCESS_TOKEN";

static NEXT_HELPER_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Runs `exact_test` in a child of this test process that leads its own
/// process group, with a verifier marker this process owns.
pub(super) fn require_contained_helper_passes(exact_test: &str, marker_name: &str, contract: &str) {
    let log_root = unique_feature_directory().join("contained-helper-child");
    fs::create_dir_all(&log_root).expect("contained helper child log root must be created");
    let stdout_path = log_root.join("stdout.log");
    let stderr_path = log_root.join("stderr.log");
    let stdout = File::create(&stdout_path).expect("contained helper stdout log must be created");
    let stderr = File::create(&stderr_path).expect("contained helper stderr log must be created");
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
        .env(VERIFY_PROCESS_TOKEN_ENV, verifier_process_token())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    let mut processes = ScenarioProcessRegistry::default();
    let process = processes
        .spawn(contract, &mut command)
        .expect("honest-red helper must spawn in scenario process containment");
    let status = processes
        .wait_for_exit(process, HELPER_TIMEOUT)
        .expect("honest-red helper must exit within its timeout");
    let terminate = processes.terminate_all();
    let reap = processes.reap_all();
    let stdout = fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
    fs::remove_dir_all(&log_root).expect("contained helper child log root must be removable");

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
        "{contract} remains an honest product red in its contained helper ({status})\nstdout:\n\
         {stdout}\nstderr:\n{stderr}"
    );
}

pub(super) fn require_helper_marker(marker_name: &str) {
    assert_eq!(
        std::env::var_os(marker_name).as_deref(),
        Some(std::ffi::OsStr::new("1")),
        "contained helper requires its parent-owned marker"
    );
}

/// The `acacia-verify-<owner>-<sequence>-<timestamp>` marker the verifier
/// runner exports, owned by this process as the helper's parent.
fn verifier_process_token() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must follow the Unix epoch")
        .as_nanos();
    format!(
        "acacia-verify-{}-{}-{timestamp}",
        std::process::id(),
        NEXT_HELPER_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}
