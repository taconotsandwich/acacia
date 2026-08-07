use std::{process::Stdio, time::Duration};

use crate::{
    bounded_process::{display_output, BoundedPipeCapture},
    scenario::{
        process_observation::{drain_worker_processes, wait_for_worker_exit},
        CargoProcessAction, ScenarioScope,
    },
};

use super::fixture;
use super::model::CargoMetadata;

const CARGO_TIMEOUT: Duration = Duration::from_secs(3_600);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CargoAction {
    Build,
    Run,
    MetadataOnly,
}

#[derive(Debug)]
pub(super) struct FacadeExecution {
    metadata: CargoMetadata,
    primary_stdout: Option<Vec<u8>>,
}

impl FacadeExecution {
    pub(super) const fn metadata(&self) -> &CargoMetadata {
        &self.metadata
    }

    pub(super) fn primary_stdout(&self) -> Result<&[u8], String> {
        self.primary_stdout
            .as_deref()
            .ok_or_else(|| "facade execution has no retained run stdout".to_owned())
    }
}

pub(super) fn execute(
    scope: &mut ScenarioScope,
    action: CargoAction,
    reviewed_lock: &fixture::ReviewedLockSnapshot,
) -> Result<FacadeExecution, String> {
    if let Err(error) = run_cargo(
        scope,
        "rust-facade-lock",
        "retained Cargo facade lock resolution",
        CargoProcessAction::ResolveReviewedLock,
    ) {
        return drain_after_failure(scope, error);
    }
    if let Err(error) = fixture::validate_resolved_lock(scope, reviewed_lock) {
        return drain_after_failure(scope, error);
    }
    let metadata_bytes = match run_cargo(
        scope,
        "rust-facade-metadata",
        "retained Cargo facade metadata",
        CargoProcessAction::Metadata,
    ) {
        Ok(bytes) => bytes,
        Err(error) => return drain_after_failure(scope, error),
    };
    let metadata = match CargoMetadata::parse(&metadata_bytes).and_then(|metadata| {
        metadata.require_repository_first_party_provenance(&fixture::crates_root()?)?;
        Ok(metadata)
    }) {
        Ok(metadata) => metadata,
        Err(error) => return drain_after_failure(scope, error),
    };
    let primary = match action {
        CargoAction::Build => Some(run_cargo(
            scope,
            "rust-facade-build",
            "retained Cargo facade build",
            CargoProcessAction::Build,
        )),
        CargoAction::Run => Some(run_cargo(
            scope,
            "rust-facade-run",
            "retained Cargo facade run",
            CargoProcessAction::RunReviewedProbe,
        )),
        CargoAction::MetadataOnly => None,
    };
    let primary_stdout = match primary {
        Some(Ok(stdout)) => Some(stdout),
        Some(Err(error)) => return drain_after_failure(scope, error),
        None => None,
    };
    drain_worker_processes(scope.processes_mut())?;
    scope.cargo_process()?.validate_executables()?;
    Ok(FacadeExecution {
        metadata,
        primary_stdout,
    })
}

fn run_cargo(
    scope: &mut ScenarioScope,
    process_name: &str,
    description: &str,
    action: CargoProcessAction,
) -> Result<Vec<u8>, String> {
    let mut command = scope.cargo_process()?.prepare(action)?;
    command.stdin(Stdio::null());
    BoundedPipeCapture::configure(&mut command);
    let process = scope.processes_mut().spawn(process_name, &mut command)?;
    let stdout = scope
        .processes_mut()
        .take_stdout(process)?
        .ok_or_else(|| format!("{description} stdout pipe was not available"))?;
    let stderr = scope
        .processes_mut()
        .take_stderr(process)?
        .ok_or_else(|| format!("{description} stderr pipe was not available"))?;
    let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, description)?;
    let wait = wait_for_worker_exit(
        scope.processes_mut(),
        process,
        &mut capture,
        description,
        CARGO_TIMEOUT,
    );
    let output = capture.finish(description);
    let mut failures = output.issues;
    if let Err(error) = &wait {
        failures.push(error.clone());
    }
    if !failures.is_empty() {
        return Err(format!(
            "{}; stdout: {}; stderr: {}",
            failures.join("; "),
            display_output(&output.stdout),
            display_output(&output.stderr)
        ));
    }
    let status = wait.expect("successful retained Cargo wait has an exit status");
    if !status.success() {
        return Err(format!(
            "{description} failed with {status}; stdout: {}; stderr: {}",
            display_output(&output.stdout),
            display_output(&output.stderr)
        ));
    }
    scope.cargo_process()?.validate_executables()?;
    Ok(output.stdout)
}

fn drain_after_failure<T>(scope: &mut ScenarioScope, error: String) -> Result<T, String> {
    match drain_worker_processes(scope.processes_mut()) {
        Ok(()) => Err(error),
        Err(drain) => Err(format!("{error}; process drain: {drain}")),
    }
}
