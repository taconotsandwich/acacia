use std::{fs::File, io::Write, path::Path, process::Stdio, time::Duration};

use serde::{Deserialize, Serialize};

use super::{
    contract::{CallbackDropZone, HierarchyCallbackObservation},
    HierarchyCallbackRequest,
};
use crate::{bounded_file::read_bounded_nofollow_regular_file, scenario::ScenarioScope};

const PROTOCOL_VERSION: u32 = 1;
const WORLD_RELATIVE_PATH: &str = "assets/worlds/main.acacia";
const CHILD_EXIT_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_RESPONSE_BYTES: u64 = 512 * 1024;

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

pub(super) fn invoke(
    scope: &mut ScenarioScope,
    request: &HierarchyCallbackRequest,
) -> Result<HierarchyCallbackObservation, String> {
    let (project_root, scenario_root) = scope
        .workspace_paths()
        .map(|(project, scenario)| (project.to_owned(), scenario.to_owned()))
        .ok_or_else(|| "reviewed hierarchy has no installed scenario workspace".to_owned())?;
    let canonical_project_root = project_root
        .canonicalize()
        .map_err(|error| format!("canonicalize isolated hierarchy project: {error}"))?;
    if canonical_project_root != project_root {
        return Err(format!(
            "isolated hierarchy project root is not canonical: expected {}",
            canonical_project_root.display()
        ));
    }
    let driver_request = DriverRequest {
        protocol_version: PROTOCOL_VERSION,
        kind: RequestKind::InvokeHierarchyDrop,
        project_root: &project_root,
        world_relative_path: Path::new(WORLD_RELATIVE_PATH),
        source_id: &request.source_id,
        target_id: &request.target_id,
        drop_zone: request.drop_zone,
        selected_node_id: request.selected_node_id.as_deref(),
    };
    let encoded_request = serde_json::to_vec(&driver_request)
        .map_err(|error| format!("encode canonical hierarchy callback request: {error}"))?;
    let stdout = invoke_child(scope, &scenario_root, &encoded_request)?;
    scope.editor_ui()?.validate_executables()?;
    decode_response(&stdout)
}

fn invoke_child(
    scope: &mut ScenarioScope,
    scenario_root: &Path,
    encoded_request: &[u8],
) -> Result<Vec<u8>, String> {
    let stdout_path = scenario_root.join("editor-hierarchy-callback.stdout");
    let stderr_path = scenario_root.join("editor-hierarchy-callback.stderr");
    let stdout = create_capture(&stdout_path, "stdout")?;
    let stderr = create_capture(&stderr_path, "stderr")?;
    let mut command = scope.editor_ui()?.hierarchy_command()?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    let process = scope
        .processes_mut()
        .spawn("editor-hierarchy-callback", &mut command)
        .map_err(|error| format!("start exact editor hierarchy callback artifact: {error}"))?;
    let mut stdin = scope
        .processes_mut()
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
    let status = scope
        .processes_mut()
        .wait_for_exit(process, CHILD_EXIT_TIMEOUT)
        .map_err(|error| format!("wait for hierarchy callback child: {error}"))?;
    let stderr = read_capture(&stderr_path, "hierarchy callback stderr")?;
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
    read_capture(&stdout_path, "hierarchy callback stdout")
}

fn create_capture(path: &Path, stream: &str) -> Result<File, String> {
    File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            format!(
                "create hierarchy callback {stream} capture {}: {error}",
                path.display()
            )
        })
}

fn read_capture(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(path, label, MAX_RESPONSE_BYTES, None)
        .map_err(|error| error.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_decoder_rejects_noncanonical_json() {
        let bytes = br#"{"kind":"hierarchy-callback-result","protocolVersion":1,"outcome":{"status":"rejected","error":{"code":"invalid-invocation","message":"x"}}}
"#;
        let error = decode_response(bytes).unwrap_err();
        assert!(error.contains("not canonical JSON"), "{error}");
    }
}
