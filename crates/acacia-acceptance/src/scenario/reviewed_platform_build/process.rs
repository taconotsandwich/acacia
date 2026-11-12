use acacia_process_supervisor::{BoundedPipeCapture, display_output};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use super::{
    PlatformBuildArtifact, PlatformBuildCase, RESULT_FILE, RESULT_LIMIT, WORKER_RESULT_ENV,
    WORKER_ROOT_ENV,
    inventory::validate_tree,
    wasm_bindgen_host::{PreparedWasmBindgen, prepare_wasm_bindgen},
    worker_host::{PreparedWorkerHost, prepare_worker_host},
};
use crate::{
    executable_artifact::{ExecutableLocations, ExecutableRole, RequiredExecutableArtifact},
    scenario::{
        ScenarioScope,
        adapters::PlatformBuildAdapter,
        process_observation::{
            drain_worker_processes, path_entry_exists, read_bounded_regular_file,
            wait_for_worker_exit,
        },
    },
};

const WORKER_TIMEOUT: Duration = Duration::from_secs(3_600);

pub(in crate::scenario) struct PlatformBuildWorkerOwnership {
    retained_test_executable: RequiredExecutableArtifact,
    retained_import_worker: RequiredExecutableArtifact,
    retained_wasm_bindgen: Option<RequiredExecutableArtifact>,
    worker_host: PreparedWorkerHost,
    prepared_wasm_bindgen: Option<PreparedWasmBindgen>,
}

impl PlatformBuildWorkerOwnership {
    fn prepare(
        workspace_root: &Path,
        scenario_root: &Path,
        executables: &ExecutableLocations,
        case: PlatformBuildCase,
    ) -> Result<Self, String> {
        let retained_test_executable = executables
            .capture(ExecutableRole::AcceptanceTest)
            .map_err(|error| format!("capture platform-build acceptance worker: {error}"))?;
        let retained_import_worker = executables
            .capture(ExecutableRole::ImportWorker)
            .map_err(|error| format!("capture platform-build import worker: {error}"))?;
        let retained_wasm_bindgen = if case == PlatformBuildCase::WebRelease {
            Some(
                executables
                    .capture(ExecutableRole::WasmBindgen)
                    .map_err(|error| {
                        format!("capture exact platform-build wasm-bindgen executable: {error}")
                    })?,
            )
        } else {
            None
        };
        retained_test_executable
            .validate_unchanged()
            .map_err(|error| format!("validate platform-build acceptance worker: {error}"))?;
        retained_import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate platform-build import worker: {error}"))?;
        let prepared_wasm_bindgen = retained_wasm_bindgen
            .as_ref()
            .map(|retained| prepare_wasm_bindgen(workspace_root, retained))
            .transpose()?;
        let worker_host = prepare_worker_host(
            scenario_root,
            &retained_test_executable,
            &retained_import_worker,
        )?;
        Ok(Self {
            retained_test_executable,
            retained_import_worker,
            retained_wasm_bindgen,
            worker_host,
            prepared_wasm_bindgen,
        })
    }

    fn execution_paths(&self) -> PlatformBuildWorkerPaths {
        PlatformBuildWorkerPaths {
            test_executable: self.worker_host.test_executable().to_path_buf(),
            import_worker: self
                .worker_host
                .import_worker
                .canonical_path()
                .to_path_buf(),
            wasm_bindgen: self
                .prepared_wasm_bindgen
                .as_ref()
                .map(|prepared| prepared.canonical_path().to_path_buf()),
        }
    }

    fn wasm_bindgen_identity(&self) -> Option<&crate::executable_artifact::ExecutableFileIdentity> {
        self.prepared_wasm_bindgen
            .as_ref()
            .map(PreparedWasmBindgen::identity)
    }

    pub(in crate::scenario) fn validate_unchanged(&self) -> Result<(), String> {
        let mut failures = Vec::new();
        if let Err(error) = self
            .worker_host
            .validate_unchanged(&self.retained_test_executable, &self.retained_import_worker)
        {
            failures.push(error);
        }
        if let Some(retained) = &self.retained_wasm_bindgen {
            if let Err(error) = retained.validate_unchanged() {
                failures.push(format!(
                    "validate retained platform-build wasm-bindgen executable: {error}"
                ));
            }
            match &self.prepared_wasm_bindgen {
                Some(prepared) => {
                    if let Err(error) = prepared.validate_unchanged(retained) {
                        failures.push(error);
                    }
                }
                None => failures.push(
                    "platform-build retained wasm-bindgen without an isolated hosted copy"
                        .to_owned(),
                ),
            }
        } else if self.prepared_wasm_bindgen.is_some() {
            failures.push(
                "platform-build isolated wasm-bindgen has no retained source artifact".to_owned(),
            );
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

struct PlatformBuildWorkerPaths {
    test_executable: PathBuf,
    import_worker: PathBuf,
    wasm_bindgen: Option<PathBuf>,
}

pub(in crate::scenario) fn execute(
    scope: &mut ScenarioScope,
    case: PlatformBuildCase,
) -> Result<PlatformBuildArtifact, String> {
    let (workspace_root, scenario_root) = scope
        .workspace_paths()
        .ok_or_else(|| "reviewed platform build has no installed scenario workspace".to_owned())?;
    let workspace_root = workspace_root.to_path_buf();
    let scenario_root = scenario_root.to_path_buf();
    let result_path = workspace_root.join(RESULT_FILE);
    if path_entry_exists(&result_path)? {
        return Err(format!(
            "platform-build result already exists at {}",
            result_path.display()
        ));
    }

    let ownership = PlatformBuildWorkerOwnership::prepare(
        &workspace_root,
        &scenario_root,
        scope.cleanup_resources.executables(),
        case,
    )?;
    let worker_paths = ownership.execution_paths();
    let expected_probe_id = scope.platform_build()?.probe_id()?;
    let expected_android_sdk_root = scope.platform_build()?.android_sdk_root()?;
    let expected_toolchain_executable_identity = match ownership.wasm_bindgen_identity() {
        Some(wasm_bindgen) => scope
            .platform_build()?
            .web_executable_identity_token(wasm_bindgen)?,
        None => scope
            .platform_build()?
            .toolchain_executable_identity_token()?,
    };
    scope
        .platform_build()?
        .install_worker_ownership(ownership)?;

    let mut command = Command::new(&worker_paths.test_executable);
    command
        .args([
            "--exact",
            case.helper_name(),
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(Stdio::null());
    BoundedPipeCapture::configure(&mut command);
    scope.platform_build()?.configure_child(&mut command)?;
    // The child recomputes this token and refuses to build unless it matches, so it must be the
    // same token the parent asserts against in the result.
    command
        .env(WORKER_ROOT_ENV, &workspace_root)
        .env(WORKER_RESULT_ENV, &result_path)
        .env(
            PlatformBuildAdapter::executable_identity_environment_variable(),
            &expected_toolchain_executable_identity,
        )
        .env(
            ExecutableRole::ImportWorker.environment_variable(),
            &worker_paths.import_worker,
        );
    if let Some(wasm_bindgen) = &worker_paths.wasm_bindgen {
        command.env(
            ExecutableRole::WasmBindgen.environment_variable(),
            wasm_bindgen,
        );
    }
    if command.get_current_dir() != Some(workspace_root.as_path()) {
        return Err(format!(
            "platform-build adapter did not bind child cwd to {}",
            workspace_root.display()
        ));
    }
    let process = scope
        .processes_mut()
        .spawn(format!("platform-{}-worker", case.as_str()), &mut command)?;
    let stdout = scope
        .processes_mut()
        .take_stdout(process)?
        .ok_or_else(|| "platform-build worker stdout pipe was not available".to_owned())?;
    let stderr = scope
        .processes_mut()
        .take_stderr(process)?
        .ok_or_else(|| "platform-build worker stderr pipe was not available".to_owned())?;
    let description = format!("platform {} worker", case.as_str());
    let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, &description)?;
    let wait = wait_for_worker_exit(
        scope.processes_mut(),
        process,
        &mut capture,
        &description,
        WORKER_TIMEOUT,
    );
    let drain = drain_worker_processes(scope.processes_mut());
    let output = capture.finish(&description);
    let mut execution_failures = output.issues;
    if let Err(error) = &wait {
        execution_failures.push(error.clone());
    }
    if let Err(error) = drain {
        execution_failures.push(error);
    }
    if !execution_failures.is_empty() {
        return Err(format!(
            "{}; stdout: {}; stderr: {}",
            execution_failures.join("; "),
            display_output(&output.stdout),
            display_output(&output.stderr)
        ));
    }
    let status = wait.expect("successful wait retains platform worker status");
    if !status.success() {
        return Err(format!(
            "platform {} worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
            case.as_str(),
            display_output(&output.stdout),
            display_output(&output.stderr),
        ));
    }
    scope.platform_build()?.validate_retained_inputs()?;
    scope.platform_build()?.validate_worker_ownership()?;
    read_result(
        &result_path,
        &workspace_root,
        case,
        &expected_probe_id,
        &expected_toolchain_executable_identity,
        expected_android_sdk_root.as_deref(),
    )
}

fn read_result(
    result_path: &Path,
    workspace_root: &Path,
    expected_case: PlatformBuildCase,
    expected_probe_id: &str,
    expected_toolchain_executable_identity: &str,
    expected_android_sdk_root: Option<&Path>,
) -> Result<PlatformBuildArtifact, String> {
    let bytes = read_bounded_regular_file(result_path, RESULT_LIMIT, "platform-build result")?;
    if bytes.is_empty() {
        return Err("platform-build result is empty".to_owned());
    }
    let artifact = serde_json::from_slice::<PlatformBuildArtifact>(&bytes)
        .map_err(|error| format!("parse platform-build result: {error}"))?;
    let canonical = serde_json::to_vec(&artifact)
        .map_err(|error| format!("canonicalize platform-build result: {error}"))?;
    if bytes != canonical {
        return Err("platform-build result is not exact canonical JSON".to_owned());
    }
    artifact.validate_header(expected_case)?;
    if artifact.toolchain_probe_id != expected_probe_id {
        return Err(format!(
            "platform-build child used probe `{}` instead of retained `{expected_probe_id}`",
            artifact.toolchain_probe_id
        ));
    }
    if artifact.toolchain_executable_identity != expected_toolchain_executable_identity {
        return Err(format!(
            "platform-build child used toolchain executable identity `{}` instead of retained \
             `{expected_toolchain_executable_identity}`",
            artifact.toolchain_executable_identity
        ));
    }
    let expected_android_sdk_root = expected_android_sdk_root
        .map(|path| {
            path.to_str().map(str::to_owned).ok_or_else(|| {
                format!("retained Android SDK path is not UTF-8: {}", path.display())
            })
        })
        .transpose()?;
    if artifact.android_sdk_root != expected_android_sdk_root {
        return Err(format!(
            "platform-build child used Android SDK {:?} instead of retained {:?}",
            artifact.android_sdk_root, expected_android_sdk_root
        ));
    }
    validate_tree(
        workspace_root,
        &artifact.linked_root,
        &artifact.linked_files,
    )?;
    validate_tree(
        workspace_root,
        &artifact.bundle_root,
        &artifact.bundle_files,
    )?;
    Ok(artifact)
}
