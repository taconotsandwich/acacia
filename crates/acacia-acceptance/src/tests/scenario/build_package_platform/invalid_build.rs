use acacia_process_supervisor::{BoundedPipeCapture, display_output};
use std::{
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use acacia_build::{BuildProfile, PlatformError, TargetPlatform};

use super::super::executable_artifacts::{
    ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact,
};
use super::{
    inventory::capture_tree,
    process::{drain_worker_processes, wait_for_worker_exit},
};
use crate::{
    FixtureIdentity, FixtureSourceKind, FixtureWorkspace, ScenarioProcessRegistry,
    identify_fixture_source,
    scenario::{prepare_command_environment, set_controlled_command_path},
};

const FIXTURE_NAME: &str = "c11_platform_build";
const CLI_TIMEOUT: Duration = Duration::from_secs(60);

#[test]
fn invalid_target_is_typed_and_publishes_no_build_artifact() {
    assert_rejected_build(
        "switch-2",
        "release",
        "unknown-platform",
        "unknown target platform 'switch-2'. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web, bare",
    );
}

#[test]
fn invalid_profile_is_typed_and_publishes_no_build_artifact() {
    assert_rejected_build(
        "web",
        "shipping",
        "unknown-profile",
        "unknown profile 'shipping'. Valid profiles: dev, release",
    );
}

struct RejectedInput {
    error_class: &'static str,
    error_message: String,
}

fn assert_rejected_build(
    target: &str,
    profile: &str,
    expected_class: &str,
    expected_message: &str,
) {
    let _environment = crate::executable_artifact::lock_test_environment();
    let rejected = typed_rejection(target, profile)
        .expect("invalid build error must retain the reviewed typed identity");
    assert_eq!(
        rejected.error_class, expected_class,
        "{}",
        rejected.error_message
    );
    assert_eq!(rejected.error_message, expected_message);

    let mut scenario = InvalidBuildCliScenario::new();
    let outcome = scenario.run(target, profile);
    scenario.finish();
    let observation = outcome.expect("real acacia CLI must reject before publishing build state");
    assert_eq!(observation.exit_code, Some(1));
    assert!(
        observation.stdout.is_empty(),
        "invalid build unexpectedly wrote stdout: {:?}",
        observation.stdout
    );
    assert_eq!(observation.stderr, format!("error: {expected_message}\n"));
}

fn typed_rejection(target: &str, profile: &str) -> Result<RejectedInput, String> {
    let rejection = match parse_build_request(target, profile) {
        Err(error) => Ok(error),
        Ok((accepted_target, accepted_profile)) => Err(format!(
            "invalid build input unexpectedly parsed as {accepted_target:?} {accepted_profile:?}"
        )),
    };
    rejection.and_then(|rejection| match rejection {
        PlatformError::UnknownPlatform(value) => {
            if value != target {
                Err(format!(
                    "unknown-platform error named `{value}` instead of `{target}`"
                ))
            } else {
                Ok(RejectedInput {
                    error_class: "unknown-platform",
                    error_message: PlatformError::UnknownPlatform(value).to_string(),
                })
            }
        }
        PlatformError::UnknownProfile(value) => {
            if value != profile {
                Err(format!(
                    "unknown-profile error named `{value}` instead of `{profile}`"
                ))
            } else {
                Ok(RejectedInput {
                    error_class: "unknown-profile",
                    error_message: PlatformError::UnknownProfile(value).to_string(),
                })
            }
        }
        other => Err(format!("unexpected invalid-build error: {other}")),
    })
}

struct CliRejection {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
}

struct InvalidBuildCliScenario {
    identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    executable: RequiredExecutableArtifact,
    hosted_executable: HostedExecutableArtifact,
    processes: ScenarioProcessRegistry,
    finished: bool,
}

impl InvalidBuildCliScenario {
    fn new() -> Self {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .expect("capture invalid-build fixture identity");
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).expect("copy invalid-build fixture");
        let executable = RequiredExecutableArtifact::from_environment(ExecutableRole::AcaciaCli)
            .expect("bind exact acacia CLI before invalid-build observation");
        let hosted_executable = executable
            .copy_into(workspace.scenario_root())
            .expect("host exact acacia CLI before invalid-build observation");
        Self {
            identity,
            workspace: Some(workspace),
            executable,
            hosted_executable,
            processes: ScenarioProcessRegistry::default(),
            finished: false,
        }
    }

    fn run(&mut self, target: &str, profile: &str) -> Result<CliRejection, String> {
        let workspace = self
            .workspace
            .as_ref()
            .ok_or_else(|| "invalid-build workspace was already removed".to_owned())?;
        let before = capture_tree(workspace.working_root(), workspace.working_root())?;

        let mut command = Command::new(self.hosted_executable.canonical_path());
        prepare_command_environment(&mut command, workspace.working_root())?;
        set_controlled_command_path(&mut command, &[])?;
        command
            .arg("build")
            .arg("--project")
            .arg(workspace.working_root())
            .arg("--target")
            .arg(target)
            .arg("--profile")
            .arg(profile)
            .stdin(Stdio::null());
        BoundedPipeCapture::configure(&mut command);
        let process = self.processes.spawn("invalid-build-cli", &mut command)?;
        let stdout = self
            .processes
            .take_stdout(process)?
            .ok_or_else(|| "invalid-build stdout pipe was not available".to_owned())?;
        let stderr = self
            .processes
            .take_stderr(process)?
            .ok_or_else(|| "invalid-build stderr pipe was not available".to_owned())?;
        let description = "invalid-build CLI";
        let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, description)?;
        let wait = wait_for_worker_exit(
            &mut self.processes,
            process,
            &mut capture,
            description,
            CLI_TIMEOUT,
        );
        let drain = drain_worker_processes(&mut self.processes);
        let output = capture.finish(description);
        let mut failures = output.issues;
        if let Err(error) = &wait {
            failures.push(error.clone());
        }
        if let Err(error) = drain {
            failures.push(error);
        }
        if !failures.is_empty() {
            return Err(format!(
                "{}; stdout: {}; stderr: {}",
                failures.join("; "),
                display_output(&output.stdout),
                display_output(&output.stderr)
            ));
        }
        let status = wait.expect("successful wait must retain invalid-build CLI status");
        let after = capture_tree(workspace.working_root(), workspace.working_root())?;
        if before != after {
            return Err(format!(
                "invalid CLI build changed its project before rejection:\nbefore {before:#?}\nafter {after:#?}"
            ));
        }
        self.executable
            .validate_unchanged()
            .map_err(|error| format!("invalid-build executable changed: {error}"))?;
        self.hosted_executable
            .validate_unchanged(&self.executable)
            .map_err(|error| format!("hosted invalid-build executable changed: {error}"))?;
        self.identity
            .validate_current_source()
            .map_err(|error| format!("invalid-build fixture source changed: {error}"))?;
        Ok(CliRejection {
            exit_code: status.code(),
            stdout: String::from_utf8(output.stdout)
                .map_err(|_| "invalid-build stdout was not UTF-8".to_owned())?,
            stderr: String::from_utf8(output.stderr)
                .map_err(|_| "invalid-build stderr was not UTF-8".to_owned())?,
        })
    }

    fn finish(mut self) {
        let terminate = self.processes.terminate_all();
        assert!(
            terminate.failures.is_empty(),
            "invalid-build process termination failed: {:?}",
            terminate.failures
        );
        let reap = self.processes.reap_all();
        assert!(
            reap.failures.is_empty(),
            "invalid-build process reaping failed: {:?}",
            reap.failures
        );
        assert!(
            self.processes.all_reaped(),
            "invalid-build process tree must be reaped before fixture removal"
        );
        self.executable
            .validate_unchanged()
            .expect("invalid-build executable must remain byte-identical");
        self.hosted_executable
            .validate_unchanged(&self.executable)
            .expect("hosted invalid-build executable must remain byte-identical");

        let workspace = self
            .workspace
            .take()
            .expect("invalid-build workspace must remain installed");
        let scenario_root = workspace.scenario_root().to_owned();
        workspace
            .remove()
            .expect("remove invalid-build fixture explicitly");
        assert!(!scenario_root.exists());
        self.identity
            .validate_current_source()
            .expect("invalid-build fixture source must remain immutable");
        self.finished = true;
    }
}

impl Drop for InvalidBuildCliScenario {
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

fn parse_build_request(
    target: &str,
    profile: &str,
) -> Result<(TargetPlatform, BuildProfile), PlatformError> {
    let profile = profile.parse::<BuildProfile>()?;
    let target = target.parse::<TargetPlatform>()?;
    Ok((target, profile))
}
