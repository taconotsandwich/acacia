use acacia_process_supervisor::{BoundedPipeCapture, display_output};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::{
    git_process::{
        apply_isolated_git_environment, create_isolated_git_config, validate_isolated_git_config,
    },
    inventory::read_bounded_artifact_file,
    local_registry::LocalRegistry,
    packages::{DiamondPublication, observe_component_diamond},
    process::{drain_worker_processes, read_bounded_regular_file, wait_for_worker_exit},
};
use crate::{
    FixtureIdentity, FixtureSourceKind, FixtureWorkspace, ScenarioProcessRegistry,
    executable_artifact::ExecutableFileIdentity,
    identify_fixture_source,
    scenario::{prepare_command_environment, set_controlled_command_path},
};

const FIXTURE_NAME: &str = "c11_package_registry";
const WORKER_FILTER: &str = concat!(
    "scenario::tests::build_package_platform::package_component_worker::",
    "component_diamond_worker"
);
const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_PACKAGE_COMPONENT_ROOT";
const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_PACKAGE_COMPONENT_RESULT";
const RESULT_SCHEMA: &str = "acacia-package-component-result";
const RESULT_VERSION: u32 = 1;
const RESULT_LIMIT: u64 = 256 * 1024;
const WORKER_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ComponentWorkerArtifact {
    schema: String,
    version: u32,
    publication: DiamondPublication,
}

pub(super) fn run_component_diamond_worker() -> Result<DiamondPublication, String> {
    let mut scenario = ComponentWorkerScenario::new()?;
    let run = scenario.run();
    let finish = scenario.finish();
    match (run, finish) {
        (Ok(publication), Ok(())) => Ok(publication),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(finish_error)) => Err(finish_error),
        (Err(error), Err(finish_error)) => Err(format!(
            "{error}; component-package worker teardown also failed: {finish_error}"
        )),
    }
}

#[test]
#[ignore = "invoked only as the contained component-package worker"]
fn component_diamond_worker() {
    let root = required_absolute_directory(WORKER_ROOT_ENV);
    let result_path = required_absolute_output(WORKER_RESULT_ENV);
    let registry_path = root.join("registry.json");
    let registry_before = read_bounded_artifact_file(&registry_path, None)
        .expect("read component-package registry before execution");
    let mut registry =
        LocalRegistry::load(&registry_path).expect("load component-package registry");
    registry
        .materialize_repositories(&root)
        .expect("materialize component-package repositories");

    let publication =
        observe_component_diamond(&root, &registry).expect("execute contained package seam");
    registry
        .verify_repositories_unchanged()
        .expect("component-package source repositories must remain unchanged");
    assert_eq!(
        read_bounded_artifact_file(&registry_path, None)
            .expect("reread component-package registry"),
        registry_before,
        "component-package registry bytes changed"
    );
    publish_result(
        &result_path,
        &ComponentWorkerArtifact {
            schema: RESULT_SCHEMA.to_owned(),
            version: RESULT_VERSION,
            publication,
        },
    )
    .expect("publish canonical component-package result");
}

struct ComponentWorkerScenario {
    identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    source_worker: ExecutableFileIdentity,
    hosted_worker: ExecutableFileIdentity,
    result_path: PathBuf,
    git_config: PathBuf,
    processes: ScenarioProcessRegistry,
    finished: bool,
}

impl ComponentWorkerScenario {
    fn new() -> Result<Self, String> {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            FIXTURE_NAME,
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .map_err(|error| format!("capture component-package fixture identity: {error}"))?;
        let workspace = FixtureWorkspace::copy_from_identity(&identity)
            .map_err(|error| format!("copy component-package fixture: {error}"))?;
        let source_worker = ExecutableFileIdentity::capture(
            std::env::current_exe()
                .map_err(|error| format!("resolve component-package test executable: {error}"))?,
        )
        .map_err(|error| format!("capture component-package test executable: {error}"))?;
        let host_root = workspace
            .scenario_root()
            .join("component-package-worker-host");
        fs::create_dir(&host_root)
            .map_err(|error| format!("create component-package worker host: {error}"))?;
        let hosted_path = host_root.join(format!(
            "acacia-package-component-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        let hosted_worker = source_worker
            .copy_into(&hosted_path)
            .map_err(|error| format!("host component-package test executable: {error}"))?;
        let result_path = workspace
            .scenario_root()
            .join("component-package-result.json");
        let git_config =
            create_isolated_git_config(&workspace.scenario_root().join("component-gitconfig"))?;

        Ok(Self {
            identity,
            workspace: Some(workspace),
            source_worker,
            hosted_worker,
            result_path,
            git_config,
            processes: ScenarioProcessRegistry::default(),
            finished: false,
        })
    }

    fn run(&mut self) -> Result<DiamondPublication, String> {
        let workspace = self
            .workspace
            .as_ref()
            .ok_or_else(|| "component-package workspace was already removed".to_owned())?;
        if super::process::path_entry_exists(&self.result_path)? {
            return Err(format!(
                "component-package result already exists at {}",
                self.result_path.display()
            ));
        }
        let mut command = Command::new(self.hosted_worker.canonical_path());
        prepare_command_environment(&mut command, workspace.working_root())?;
        set_controlled_command_path(&mut command, &[])?;
        command
            .args([
                "--exact",
                WORKER_FILTER,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(WORKER_ROOT_ENV, workspace.working_root())
            .env(WORKER_RESULT_ENV, &self.result_path)
            .stdin(Stdio::null());
        BoundedPipeCapture::configure(&mut command);
        apply_isolated_git_environment(&mut command, &self.git_config);

        let process = self
            .processes
            .spawn("component-package-worker", &mut command)?;
        let stdout = self
            .processes
            .take_stdout(process)?
            .ok_or_else(|| "component-package worker stdout pipe was not available".to_owned())?;
        let stderr = self
            .processes
            .take_stderr(process)?
            .ok_or_else(|| "component-package worker stderr pipe was not available".to_owned())?;
        let description = "component-package worker";
        let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, description)?;
        let wait = wait_for_worker_exit(
            &mut self.processes,
            process,
            &mut capture,
            description,
            WORKER_TIMEOUT,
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
        let status = wait.expect("successful wait must retain component-package worker status");
        if !status.success() {
            return Err(format!(
                "component-package worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
                display_output(&output.stdout),
                display_output(&output.stderr)
            ));
        }
        self.validate_workers()?;
        self.identity
            .validate_current_source()
            .map_err(|error| format!("component-package fixture source changed: {error}"))?;
        read_result(&self.result_path)
    }

    fn validate_workers(&self) -> Result<(), String> {
        validate_isolated_git_config(&self.git_config)?;
        self.source_worker
            .validate_unchanged()
            .map_err(|error| format!("component-package source worker changed: {error}"))?;
        self.hosted_worker
            .validate_unchanged()
            .map_err(|error| format!("component-package hosted worker changed: {error}"))?;
        self.hosted_worker
            .validate_same_bytes(&self.source_worker)
            .map_err(|error| format!("component-package hosted worker identity: {error}"))
    }

    fn finish(mut self) -> Result<(), String> {
        let mut violations = Vec::new();
        let terminate = self.processes.terminate_all();
        violations.extend(
            terminate
                .failures
                .into_iter()
                .map(|failure| format!("terminate {}: {}", failure.resource, failure.message)),
        );
        let reap = self.processes.reap_all();
        violations.extend(
            reap.failures
                .into_iter()
                .map(|failure| format!("reap {}: {}", failure.resource, failure.message)),
        );
        if !self.processes.all_reaped() {
            violations.push("component-package process tree was not fully reaped".to_owned());
        }
        if let Err(error) = self.validate_workers() {
            violations.push(error);
        }
        let can_remove = self.processes.all_reaped();
        if let Some(workspace) = self.workspace.take() {
            let scenario_root = workspace.scenario_root().to_owned();
            if can_remove {
                if let Err(error) = workspace.remove() {
                    violations.push(format!("remove component-package workspace: {error}"));
                } else if scenario_root.exists() {
                    violations.push(format!(
                        "component-package scenario root remains at {}",
                        scenario_root.display()
                    ));
                }
            } else {
                std::mem::forget(workspace);
            }
        }
        if let Err(error) = self.identity.validate_current_source() {
            violations.push(format!("component-package fixture source changed: {error}"));
        }
        self.finished = true;
        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations.join("; "))
        }
    }
}

impl Drop for ComponentWorkerScenario {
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

fn publish_result(path: &Path, result: &ComponentWorkerArtifact) -> Result<(), String> {
    let bytes =
        serde_json::to_vec(result).map_err(|error| format!("encode component result: {error}"))?;
    if bytes.is_empty() || bytes.len() as u64 > RESULT_LIMIT {
        return Err(format!(
            "component-package result size {} is outside 1..={RESULT_LIMIT}",
            bytes.len()
        ));
    }
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("create component-package result: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("persist component-package result: {error}"))
}

fn read_result(path: &Path) -> Result<DiamondPublication, String> {
    let bytes = read_bounded_regular_file(path, RESULT_LIMIT, "component-package result")?;
    if bytes.is_empty() {
        return Err(format!(
            "component-package result must be one regular file of 1..={RESULT_LIMIT} bytes"
        ));
    }
    decode_result(&bytes)
}

fn decode_result(bytes: &[u8]) -> Result<DiamondPublication, String> {
    if bytes.is_empty() || bytes.len() as u64 > RESULT_LIMIT {
        return Err(format!(
            "component-package result size {} is outside 1..={RESULT_LIMIT}",
            bytes.len()
        ));
    }
    let result = serde_json::from_slice::<ComponentWorkerArtifact>(bytes)
        .map_err(|error| format!("parse component-package result: {error}"))?;
    let canonical = serde_json::to_vec(&result)
        .map_err(|error| format!("canonicalize component-package result: {error}"))?;
    if bytes != canonical {
        return Err("component-package result is not exact canonical JSON".to_owned());
    }
    if result.schema != RESULT_SCHEMA || result.version != RESULT_VERSION {
        return Err(format!(
            "component-package result identifies `{}` v{} instead of `{RESULT_SCHEMA}` \
             v{RESULT_VERSION}",
            result.schema, result.version
        ));
    }
    Ok(result.publication)
}

fn required_absolute_directory(variable: &str) -> PathBuf {
    let path = PathBuf::from(std::env::var_os(variable).expect("worker path is required"));
    assert!(path.is_absolute(), "{variable} must be absolute");
    assert!(path.is_dir(), "{variable} must identify a directory");
    path
}

fn required_absolute_output(variable: &str) -> PathBuf {
    let path = PathBuf::from(std::env::var_os(variable).expect("worker output is required"));
    assert!(path.is_absolute(), "{variable} must be absolute");
    assert!(
        !super::process::path_entry_exists(&path).expect("inspect worker output path"),
        "{variable} must not already exist"
    );
    path
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn artifact() -> ComponentWorkerArtifact {
        ComponentWorkerArtifact {
            schema: RESULT_SCHEMA.to_owned(),
            version: RESULT_VERSION,
            publication: DiamondPublication {
                seam: "reviewed seam".to_owned(),
                graph: Vec::new(),
                reviewed_graph: Vec::new(),
                lock_bytes: String::new(),
                reviewed_lock_bytes: String::new(),
                checkout_projection: Vec::new(),
                checkout_files: BTreeSet::new(),
                cache_repositories: Vec::new(),
                reviewed_cache_repositories: Vec::new(),
            },
        }
    }

    #[test]
    fn component_result_rejects_noncanonical_or_oversized_bytes() {
        let mut noncanonical = serde_json::to_vec(&artifact()).unwrap();
        noncanonical.push(b'\n');
        assert!(
            decode_result(&noncanonical)
                .unwrap_err()
                .contains("not exact canonical JSON")
        );

        let oversized = vec![b' '; RESULT_LIMIT as usize + 1];
        assert!(decode_result(&oversized).unwrap_err().contains("outside"));
    }
}
