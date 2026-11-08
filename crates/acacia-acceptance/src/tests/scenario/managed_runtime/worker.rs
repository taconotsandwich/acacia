use std::{
    fs::{self, File},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use crate::{
    FixtureIdentity, FixtureSourceKind, FixtureWorkspace, ScenarioProcessRegistry,
    identify_fixture_source,
    scenario::reviewed_managed::{
        MANAGED_CLOCK_ENV, ManagedClockArtifact, ManagedWorkerArtifact, ManagedWorkerCase,
        RESULT_FILE, read_strict_result, worker_clr_environment,
    },
};

const FIXTURE_NAME: &str = "managed_runtime";
const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_ROOT";
const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_MANAGED_WORKER_RESULT";
const WORKER_TIMEOUT: Duration = Duration::from_secs(600);

pub(super) struct ManagedWorkerScenario {
    identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    processes: ScenarioProcessRegistry,
    finished: bool,
}

impl ManagedWorkerScenario {
    pub(super) fn new() -> Self {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .expect("capture immutable managed-runtime fixture identity");
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).expect("copy managed-runtime fixture");
        Self {
            identity,
            workspace: Some(workspace),
            processes: ScenarioProcessRegistry::default(),
            finished: false,
        }
    }

    pub(super) fn run(&mut self, case: ManagedWorkerCase) -> Result<ManagedWorkerArtifact, String> {
        let workspace = self
            .workspace
            .as_ref()
            .ok_or_else(|| "managed worker workspace was already removed".to_owned())?;
        let result_path = workspace.working_root().join(RESULT_FILE);
        if result_path.exists() {
            return Err(format!(
                "managed worker result already exists at {}",
                result_path.display()
            ));
        }
        let log_root = workspace
            .scenario_root()
            .join(format!("{}-logs", case.as_str()));
        fs::create_dir_all(&log_root)
            .map_err(|error| format!("create managed worker log directory: {error}"))?;
        let stdout_path = log_root.join("stdout.log");
        let stderr_path = log_root.join("stderr.log");
        let stdout = File::create(&stdout_path)
            .map_err(|error| format!("create managed worker stdout log: {error}"))?;
        let stderr = File::create(&stderr_path)
            .map_err(|error| format!("create managed worker stderr log: {error}"))?;
        let clock = ManagedClockArtifact::reviewed_for(case);

        let mut command = Command::new(
            std::env::current_exe()
                .map_err(|error| format!("resolve managed worker test binary: {error}"))?,
        );
        command
            .args([
                "--exact",
                case.helper_name(),
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(WORKER_ROOT_ENV, workspace.working_root())
            .env(WORKER_RESULT_ENV, &result_path)
            .env(MANAGED_CLOCK_ENV, clock.environment_value())
            .envs(worker_clr_environment(workspace.working_root()))
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        let process = self
            .processes
            .spawn(format!("managed-{}-worker", case.as_str()), &mut command)?;
        let status = self.processes.wait_for_exit(process, WORKER_TIMEOUT)?;
        if !status.success() {
            return Err(format!(
                "managed {} worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
                case.as_str(),
                fs::read_to_string(&stdout_path).unwrap_or_default(),
                fs::read_to_string(&stderr_path).unwrap_or_default(),
            ));
        }

        read_strict_result(&result_path, workspace.working_root(), case, clock)
    }

    pub(super) fn finish(mut self) {
        let terminate = self.processes.terminate_all();
        assert!(
            terminate.failures.is_empty(),
            "managed worker termination failed: {:?}",
            terminate.failures
        );
        let reap = self.processes.reap_all();
        assert!(
            reap.failures.is_empty(),
            "managed worker reaping failed: {:?}",
            reap.failures
        );
        assert!(
            self.processes.all_reaped(),
            "managed child and descendants must be reaped before fixture removal"
        );
        let workspace = self
            .workspace
            .take()
            .expect("managed worker workspace must remain installed");
        let scenario_root = workspace.scenario_root().to_owned();
        workspace
            .remove()
            .expect("remove managed worker workspace after reaping");
        assert!(!scenario_root.exists());
        self.identity
            .validate_current_source()
            .expect("managed fixture source must remain byte-for-byte immutable");
        self.finished = true;
    }
}

impl Drop for ManagedWorkerScenario {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let reaped = self.processes.emergency_cleanup();
        if let Some(workspace) = self.workspace.take() {
            if reaped {
                let _ = workspace.remove();
            } else {
                std::mem::forget(workspace);
            }
        }
    }
}
