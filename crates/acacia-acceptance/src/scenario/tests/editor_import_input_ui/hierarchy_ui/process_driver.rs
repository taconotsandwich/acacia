use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::ScenarioProcessRegistry;

use super::{
    super::super::executable_artifacts::{ExecutableRole, RequiredExecutableArtifact},
    run_mixed_dimension_callback, run_multiple_root_callback, CallbackDropZone,
    HeadlessSlintHierarchyCallback, HierarchyCallbackObservation, HierarchyCallbackRequest,
};

const PROTOCOL_VERSION: u32 = 1;
const MODE_ARGUMENT: &str = "--acceptance-hierarchy-callback-driver";
const WORLD_RELATIVE_PATH: &str = "assets/worlds/main.acacia";
const CHILD_EXIT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_RESPONSE_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum RequestKind {
    InvokeHierarchyDrop,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DriverRequest<'a> {
    protocol_version: u32,
    kind: RequestKind,
    project_root: &'a Path,
    world_relative_path: &'a Path,
    source_id: &'a str,
    target_id: &'a str,
    drop_zone: CallbackDropZone,
    selected_node_id: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum ResponseKind {
    HierarchyCallbackResult,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DriverResponse {
    protocol_version: u32,
    kind: ResponseKind,
    outcome: DriverOutcome,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "status")]
enum DriverOutcome {
    Observed {
        observation: Box<HierarchyCallbackObservation>,
    },
    Rejected {
        error: DriverErrorProjection,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum DriverErrorCode {
    InvalidInvocation,
    RequestTooLarge,
    InvalidNdjson,
    NonCanonicalRequest,
    UnsupportedProtocol,
    InvalidProjectRoot,
    InvalidWorldPath,
    ProjectOpenFailed,
    SelectionSetupFailed,
    HeadlessPlatformFailed,
    CallbackTargetMissing,
    CallbackNotDispatched,
    ProjectionFailed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DriverErrorProjection {
    code: DriverErrorCode,
    message: String,
}

struct RealHierarchyCallback {
    executable: RequiredExecutableArtifact,
    import_worker: RequiredExecutableArtifact,
}

impl RealHierarchyCallback {
    fn from_environment() -> Result<Self, String> {
        let executable =
            RequiredExecutableArtifact::from_environment(ExecutableRole::EditorUiDriver)
                .map_err(|error| error.to_string())?;
        let import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .map_err(|error| error.to_string())?;
        Ok(Self {
            executable,
            import_worker,
        })
    }

    fn invoke_child(&self, project_root: &Path, encoded_request: &[u8]) -> Result<Vec<u8>, String> {
        let scenario_root = project_root
            .parent()
            .ok_or_else(|| "isolated hierarchy project has no scenario root".to_owned())?;
        let stdout_path = scenario_root.join("hierarchy-callback.stdout");
        let stderr_path = scenario_root.join("hierarchy-callback.stderr");
        let stdout = File::create(&stdout_path)
            .map_err(|error| format!("create hierarchy callback stdout capture: {error}"))?;
        let stderr = File::create(&stderr_path)
            .map_err(|error| format!("create hierarchy callback stderr capture: {error}"))?;
        let mut command = Command::new(self.executable.canonical_path());
        command
            .arg(MODE_ARGUMENT)
            .env(
                ExecutableRole::ImportWorker.environment_variable(),
                self.import_worker.canonical_path(),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));

        let mut processes = ScenarioProcessRegistry::default();
        let process = processes
            .spawn("editor-hierarchy-callback", &mut command)
            .map_err(|error| format!("start exact editor hierarchy callback artifact: {error}"))?;
        let exchange = (|| {
            let mut stdin = processes
                .take_stdin(process)
                .map_err(|error| format!("take hierarchy callback stdin: {error}"))?
                .ok_or_else(|| "hierarchy callback stdin was not piped".to_owned())?;
            stdin
                .write_all(encoded_request)
                .map_err(|error| format!("write hierarchy callback request: {error}"))?;
            stdin
                .write_all(b"\n")
                .map_err(|error| format!("terminate hierarchy callback request: {error}"))?;
            stdin
                .flush()
                .map_err(|error| format!("flush hierarchy callback request: {error}"))?;
            drop(stdin);
            processes
                .wait_for_exit(process, CHILD_EXIT_TIMEOUT)
                .map_err(|error| format!("wait for hierarchy callback child: {error}"))
        })();

        let terminate = processes.terminate_all();
        let reap = processes.reap_all();
        if !terminate.failures.is_empty() {
            return Err(format!(
                "hierarchy callback termination failed: {:?}",
                terminate.failures
            ));
        }
        if !reap.failures.is_empty() {
            return Err(format!(
                "hierarchy callback reaping failed: {:?}",
                reap.failures
            ));
        }
        if !processes.all_reaped() {
            return Err("hierarchy callback child tree was not fully reaped".to_owned());
        }
        let status = exchange?;
        let stderr = fs::read(&stderr_path)
            .map_err(|error| format!("read hierarchy callback stderr capture: {error}"))?;
        if !status.success() {
            return Err(format!(
                "hierarchy callback child exited with {status}: {}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        if !stderr.is_empty() {
            return Err(format!(
                "hierarchy callback child emitted stderr: {}",
                String::from_utf8_lossy(&stderr)
            ));
        }
        let stdout = fs::read(&stdout_path)
            .map_err(|error| format!("read hierarchy callback stdout capture: {error}"))?;
        if stdout.len() > MAX_RESPONSE_BYTES {
            return Err(format!(
                "hierarchy callback response exceeded {MAX_RESPONSE_BYTES} bytes"
            ));
        }
        Ok(stdout)
    }
}

impl HeadlessSlintHierarchyCallback for RealHierarchyCallback {
    fn invoke(
        &mut self,
        project_root: &Path,
        request: &HierarchyCallbackRequest,
    ) -> Result<HierarchyCallbackObservation, String> {
        let canonical_project_root = project_root
            .canonicalize()
            .map_err(|error| format!("canonicalize isolated hierarchy project: {error}"))?;
        if canonical_project_root != project_root {
            return Err(format!(
                "isolated hierarchy project root is not canonical: expected {}",
                canonical_project_root.display()
            ));
        }
        let request = DriverRequest {
            protocol_version: PROTOCOL_VERSION,
            kind: RequestKind::InvokeHierarchyDrop,
            project_root,
            world_relative_path: Path::new(WORLD_RELATIVE_PATH),
            source_id: &request.source_id,
            target_id: &request.target_id,
            drop_zone: request.drop_zone,
            selected_node_id: request.selected_node_id.as_deref(),
        };
        let encoded_request = serde_json::to_vec(&request)
            .map_err(|error| format!("encode canonical hierarchy callback request: {error}"))?;
        let stdout = self.invoke_child(project_root, &encoded_request);
        let artifact_result = self
            .executable
            .validate_unchanged()
            .map_err(|error| error.to_string());
        let import_worker_result = self
            .import_worker
            .validate_unchanged()
            .map_err(|error| error.to_string());
        let stdout = stdout?;
        artifact_result?;
        import_worker_result?;
        decode_response(&stdout)
    }
}

fn decode_response(bytes: &[u8]) -> Result<HierarchyCallbackObservation, String> {
    if bytes.is_empty()
        || !bytes.ends_with(b"\n")
        || bytes[..bytes.len() - 1].contains(&b'\n')
        || bytes[..bytes.len() - 1].contains(&b'\r')
    {
        return Err(
            "hierarchy callback must return exactly one newline-terminated JSON object".to_owned(),
        );
    }
    let payload = &bytes[..bytes.len() - 1];
    let response: DriverResponse = serde_json::from_slice(payload)
        .map_err(|error| format!("decode closed hierarchy callback response: {error}"))?;
    let canonical = serde_json::to_vec(&response)
        .map_err(|error| format!("canonicalize hierarchy callback response: {error}"))?;
    if canonical != payload {
        return Err("hierarchy callback response was not canonical JSON".to_owned());
    }
    if response.protocol_version != PROTOCOL_VERSION {
        return Err(format!(
            "hierarchy callback protocol version {} did not match {PROTOCOL_VERSION}",
            response.protocol_version
        ));
    }
    if response.kind != ResponseKind::HierarchyCallbackResult {
        return Err("hierarchy callback returned the wrong response kind".to_owned());
    }
    match response.outcome {
        DriverOutcome::Observed { observation } => Ok(*observation),
        DriverOutcome::Rejected { error } => Err(format!(
            "hierarchy callback driver rejected the request as {:?}: {}",
            error.code, error.message
        )),
    }
}

#[test]
fn real_hierarchy_callback_promotes_camera_to_a_second_ordered_root() {
    let mut driver =
        RealHierarchyCallback::from_environment().expect("bind exact editor UI driver artifact");

    run_multiple_root_callback(&mut driver)
        .expect("the reviewed multiple-root callback transition must qualify");
}

#[test]
fn real_hierarchy_callback_rejects_a_mixed_dimension_parent_without_mutation() {
    let mut driver =
        RealHierarchyCallback::from_environment().expect("bind exact editor UI driver artifact");

    run_mixed_dimension_callback(&mut driver)
        .expect("the reviewed mixed-dimension callback failure must qualify");
}
