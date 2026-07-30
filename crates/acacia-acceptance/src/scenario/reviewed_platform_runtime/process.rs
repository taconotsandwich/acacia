use std::{
    fs::OpenOptions,
    io::Write as _,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use super::{
    artifact::{
        TargetRuntimeRequest, TargetRuntimeResult, CONTROLLED_FRAME_COUNT, PROTOCOL_VERSION,
        REQUEST_SCHEMA,
    },
    files::TargetRuntimeArtifacts,
};
use crate::{
    bounded_file::read_bounded_nofollow_regular_file,
    bounded_process::{display_output, BoundedPipeCapture},
    scenario::{
        process_observation::{
            drain_worker_processes, path_entry_exists, read_bounded_regular_file,
            wait_for_worker_exit,
        },
        ScenarioScope,
    },
};

const REQUEST_FILE: &str = "target-runtime-request.json";
const RESULT_FILE: &str = "target-runtime-result.json";
const REQUEST_LIMIT: u64 = 64 * 1024;
const RESULT_LIMIT: u64 = 64 * 1024;
const RUNNER_TIMEOUT: Duration = Duration::from_secs(3_600);

pub(super) struct TargetRuntimeExecution {
    pub request_bytes: Vec<u8>,
    pub result_bytes: Vec<u8>,
    pub result: TargetRuntimeResult,
}

pub(super) fn execute(
    scope: &mut ScenarioScope,
    artifacts: &TargetRuntimeArtifacts,
) -> Result<TargetRuntimeExecution, String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "target-runtime scenario has no installed workspace".to_owned())?;
    let workspace_root = workspace_root.to_path_buf();
    let request_path = workspace_root.join(REQUEST_FILE);
    let result_path = workspace_root.join(RESULT_FILE);
    for (path, label) in [
        (&request_path, "target-runtime request"),
        (&result_path, "target-runtime result"),
    ] {
        if path_entry_exists(path)? {
            return Err(format!("{label} already exists at {}", path.display()));
        }
    }

    let configuration = scope.platform_build()?.target_device_configuration()?;
    let request = TargetRuntimeRequest {
        schema: REQUEST_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: configuration.target().as_str().to_owned(),
        probe_id: configuration.probe_id().to_owned(),
        device_id: configuration.device_id().to_owned(),
        timestep_seconds_bits: configuration.timestep_seconds_bits(),
        controlled_frame_count: CONTROLLED_FRAME_COUNT,
        package: artifacts.package_input()?,
        executable: artifacts.executable_input()?,
    };
    request.validate()?;
    let request_bytes = write_request(&request_path, &request)?;

    let mut command = Command::new(configuration.runner());
    command
        .arg("--request")
        .arg(&request_path)
        .arg("--result")
        .arg(&result_path)
        .stdin(Stdio::null());
    BoundedPipeCapture::configure(&mut command);
    scope.platform_build()?.configure_child(&mut command)?;
    if command.get_current_dir() != Some(workspace_root.as_path()) {
        return Err(format!(
            "target-runtime adapter did not bind runner cwd to {}",
            workspace_root.display()
        ));
    }
    let process = scope.processes_mut().spawn(
        format!("target-runtime-{}-runner", configuration.target()),
        &mut command,
    )?;
    let stdout = scope
        .processes_mut()
        .take_stdout(process)?
        .ok_or_else(|| "target-runtime runner stdout pipe was not available".to_owned())?;
    let stderr = scope
        .processes_mut()
        .take_stderr(process)?
        .ok_or_else(|| "target-runtime runner stderr pipe was not available".to_owned())?;
    let description = format!("target-runtime {} runner", configuration.target());
    let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, &description)?;
    let wait = wait_for_worker_exit(
        scope.processes_mut(),
        process,
        &mut capture,
        &description,
        RUNNER_TIMEOUT,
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
    let status = wait.expect("successful target-runtime wait retains runner status");
    if !status.success() {
        return Err(format!(
            "{description} failed with {status}\nstdout:\n{}\nstderr:\n{}",
            display_output(&output.stdout),
            display_output(&output.stderr)
        ));
    }

    validate_request_unchanged(&request_path, &request_bytes)?;
    artifacts.validate_unchanged()?;
    scope.platform_build()?.validate_retained_inputs()?;
    let (result_bytes, result) = read_result(&result_path)?;
    Ok(TargetRuntimeExecution {
        request_bytes,
        result_bytes,
        result,
    })
}

fn write_request(path: &Path, request: &TargetRuntimeRequest) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(request)
        .map_err(|error| format!("serialize canonical target-runtime request: {error}"))?;
    if bytes.is_empty() || bytes.len() as u64 > REQUEST_LIMIT {
        return Err(format!(
            "target-runtime request length {} is outside 1..={REQUEST_LIMIT}",
            bytes.len()
        ));
    }
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            format!(
                "create target-runtime request {} without replacement: {error}",
                path.display()
            )
        })?;
    file.write_all(&bytes)
        .map_err(|error| format!("write target-runtime request: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("sync target-runtime request: {error}"))?;
    Ok(bytes)
}

fn validate_request_unchanged(path: &Path, expected: &[u8]) -> Result<(), String> {
    let observed = read_bounded_nofollow_regular_file(
        path,
        "target-runtime request",
        REQUEST_LIMIT,
        Some(expected.len() as u64),
    )
    .map_err(|error| error.to_string())?;
    if observed == expected {
        Ok(())
    } else {
        Err("target-runtime runner changed its canonical request".to_owned())
    }
}

fn read_result(path: &Path) -> Result<(Vec<u8>, TargetRuntimeResult), String> {
    let bytes = read_bounded_regular_file(path, RESULT_LIMIT, "target-runtime result")?;
    if bytes.is_empty() {
        return Err("target-runtime result is empty".to_owned());
    }
    let result = serde_json::from_slice::<TargetRuntimeResult>(&bytes)
        .map_err(|error| format!("parse target-runtime result: {error}"))?;
    result.validate_protocol()?;
    let canonical = serde_json::to_vec(&result)
        .map_err(|error| format!("canonicalize target-runtime result: {error}"))?;
    if canonical != bytes {
        return Err("target-runtime result is not exact canonical JSON".to_owned());
    }
    Ok((bytes, result))
}

#[cfg(test)]
mod tests {
    use acacia_validation::EvidenceDigest;

    use super::*;
    use crate::scenario::reviewed_platform_runtime::artifact::{
        expected_world_projection, TargetRuntimeFileIdentity, RESULT_SCHEMA,
    };

    #[test]
    fn result_reader_rejects_noncanonical_json_without_prequalifying_observations() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("result.json");
        let result = TargetRuntimeResult {
            schema: RESULT_SCHEMA.to_owned(),
            version: PROTOCOL_VERSION,
            target: "windows".to_owned(),
            probe_id: "windows-actual-target-runner".to_owned(),
            device_id: "windows-device".to_owned(),
            timestep_seconds_bits: (1.0_f32 / 60.0).to_bits(),
            launch_error: None,
            frame_count: 2,
            world: expected_world_projection(),
            launched_package: identity("probe.zip", b"package"),
            launched_executable: identity("probe.exe", b"executable"),
        };
        let mut bytes = serde_json::to_vec(&result).unwrap();
        bytes.push(b'\n');
        std::fs::write(&path, bytes).unwrap();

        let error = read_result(&path).unwrap_err();
        assert!(error.contains("not exact canonical JSON"), "{error}");
    }

    fn identity(file_name: &str, bytes: &[u8]) -> TargetRuntimeFileIdentity {
        TargetRuntimeFileIdentity {
            file_name: file_name.to_owned(),
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(bytes),
        }
    }
}
