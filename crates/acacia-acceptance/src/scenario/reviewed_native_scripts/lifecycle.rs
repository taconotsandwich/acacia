use std::{
    fs::OpenOptions,
    io::Write as _,
    path::Path,
    process::{ExitStatus, Stdio},
    time::Duration,
};

use acacia_asset::hash_bytes;

use super::{
    artifact::{
        NativeCodeArtifact, NativeWorkerArtifact, NativeWorkerCase, RESULT_FILE, RESULT_LIMIT,
        WORKER_PLUGIN_ENV, WORKER_PROBE_ENV, WORKER_RESULT_ENV, WORKER_ROOT_ENV,
    },
    fixture::trace_projection,
};
use crate::{
    bounded_file::read_bounded_nofollow_regular_file,
    bounded_process::{display_output, BoundedPipeCapture},
    scenario::native_ffi_fixture::NativeFfiFixtureIdentity,
    scenario::process_observation::{drain_worker_processes, wait_for_worker_exit},
    FixedTimestep, ScenarioFailure, ScenarioScope,
};

const WORKER_TIMEOUT: Duration = Duration::from_secs(60);
const PROJECT_MANIFEST_LIMIT: usize = 4096;

#[cfg(test)]
pub(super) const SCRIPTED_CHILD_ID: &str = "11000000-0000-0000-0000-000000000002";
#[cfg(test)]
pub(super) const LIFECYCLE_WORLD: &str = r#"
[node_file]
id = "11000000-0000-0000-0000-000000000000"
name = "native-script-lifecycle"
format_version = 1

[[node]]
id = "11000000-0000-0000-0000-000000000001"
name = "Root"
dimension = "3d"

[[node]]
id = "11000000-0000-0000-0000-000000000002"
name = "ScriptedChild"
parent = "11000000-0000-0000-0000-000000000001"
dimension = "3d"

[node.scripts."acacia_acceptance_native_script_probe::LifecycleProbe"]
"#;

#[derive(Debug)]
pub(super) enum LifecycleExecution {
    Completed {
        artifact: NativeWorkerArtifact,
        native_script_failure_count: u64,
    },
    ProcessExited {
        status: ExitStatus,
        diagnostic: String,
    },
}

pub(super) fn prepare(scope: &ScenarioScope) -> Result<(), String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "native lifecycle preparation requires an installed workspace".to_owned())?;
    let plugin_root = scope.native_ffi_fixture()?.plugin_root()?;
    let plugin_path = plugin_root.to_str().ok_or_else(|| {
        format!(
            "native-script plugin root is not exact UTF-8: {}",
            plugin_root.display()
        )
    })?;
    if plugin_path.contains('\'') {
        return Err(
            "native-script plugin root contains a quote that cannot enter the reviewed TOML literal"
                .to_owned(),
        );
    }
    let bytes = format!(
        "[project]\nname = \"native-script-lifecycle\"\nversion = \"0.1.0\"\n\n\
         [engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = []\n\n\
         [native_plugins]\nnative_script_probe = {{ path = '{plugin_path}', importers = false }}\n"
    );
    if bytes.len() > PROJECT_MANIFEST_LIMIT {
        return Err(format!(
            "native lifecycle project manifest exceeds {PROJECT_MANIFEST_LIMIT} bytes"
        ));
    }
    let path = workspace_root.join("acacia.toml");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    }
    let mut file = options
        .open(&path)
        .map_err(|error| format!("create native lifecycle project manifest: {error}"))?;
    file.write_all(bytes.as_bytes())
        .map_err(|error| format!("write native lifecycle project manifest: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("sync native lifecycle project manifest: {error}"))
}

pub(super) fn execute(scope: &mut ScenarioScope) -> Result<LifecycleExecution, String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "native lifecycle execution requires an installed workspace".to_owned())?;
    let workspace_root = workspace_root.to_owned();
    let result_path = workspace_root.join(RESULT_FILE);
    require_absent(&result_path, "native worker result")?;

    let (mut command, fixture, plugin_root) = {
        let fixture_adapter = scope.native_ffi_fixture()?;
        (
            fixture_adapter.command()?,
            fixture_adapter.identity()?,
            fixture_adapter.plugin_root()?,
        )
    };
    command
        .args([
            "--exact",
            NativeWorkerCase::Lifecycle.helper_name(),
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(WORKER_ROOT_ENV, &workspace_root)
        .env(WORKER_RESULT_ENV, &result_path)
        .env(WORKER_PLUGIN_ENV, &plugin_root)
        .env(WORKER_PROBE_ENV, &fixture.probe_hosted_path)
        .env("RUST_BACKTRACE", "1")
        .stdin(Stdio::null());
    BoundedPipeCapture::configure(&mut command);
    let process = scope
        .processes_mut()
        .spawn("native-lifecycle-worker", &mut command)?;
    let stdout = scope
        .processes_mut()
        .take_stdout(process)?
        .ok_or_else(|| "native lifecycle worker stdout pipe was unavailable".to_owned())?;
    let stderr = scope
        .processes_mut()
        .take_stderr(process)?
        .ok_or_else(|| "native lifecycle worker stderr pipe was unavailable".to_owned())?;
    let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, "native lifecycle worker")?;
    let wait = wait_for_worker_exit(
        scope.processes_mut(),
        process,
        &mut capture,
        "native lifecycle worker",
        WORKER_TIMEOUT,
    );
    let drain = drain_worker_processes(scope.processes_mut());
    let output = capture.finish("native lifecycle worker");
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
    scope.native_ffi_fixture()?.identity()?;
    let status = wait.expect("successful native worker wait retains its exit status");
    if !status.success() {
        let diagnostic = process_diagnostic(status, &output.stdout, &output.stderr);
        scope.record_failure(
            ScenarioFailure::process_exited("native-lifecycle-worker", status)
                .map_err(|error| error.to_string())?,
        )?;
        return Ok(LifecycleExecution::ProcessExited { status, diagnostic });
    }

    let artifact = read_strict_result(&result_path, &fixture)?;
    validate_runtime_execution(&artifact)?;
    let native_script_failure_count = count_native_script_failures(&output.stderr);
    Ok(LifecycleExecution::Completed {
        artifact,
        native_script_failure_count,
    })
}

fn read_strict_result(
    result_path: &Path,
    fixture: &NativeFfiFixtureIdentity,
) -> Result<NativeWorkerArtifact, String> {
    let bytes =
        read_bounded_nofollow_regular_file(result_path, "native worker result", RESULT_LIMIT, None)
            .map_err(|error| error.to_string())?;
    if bytes.is_empty() {
        return Err("native worker result is empty".to_owned());
    }
    let artifact = serde_json::from_slice::<NativeWorkerArtifact>(&bytes)
        .map_err(|error| format!("parse native worker result: {error}"))?;
    let canonical = serde_json::to_vec(&artifact)
        .map_err(|error| format!("canonicalize native worker result: {error}"))?;
    if bytes != canonical {
        return Err("native worker result is not exact canonical JSON".to_owned());
    }
    artifact.validate_header(NativeWorkerCase::Lifecycle)?;
    validate_code_artifact(
        &artifact.worker,
        &fixture.worker_hosted_path,
        fixture.worker_byte_length,
        fixture.worker_sha256.as_ref(),
        "acceptance test worker",
    )?;
    validate_code_artifact(
        &artifact.probe,
        &fixture.probe_hosted_path,
        fixture.probe_byte_length,
        fixture.probe_sha256.as_ref(),
        "native-script probe",
    )?;
    if artifact.abi_marker != acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1 {
        return Err(format!(
            "native worker ABI marker {:#010x} is not reviewed {:#010x}",
            artifact.abi_marker,
            acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
        ));
    }
    Ok(artifact)
}

fn validate_code_artifact(
    artifact: &NativeCodeArtifact,
    expected_path: &Path,
    expected_length: u64,
    expected_sha256: &str,
    label: &str,
) -> Result<(), String> {
    if Path::new(&artifact.path) != expected_path
        || artifact.byte_length != expected_length
        || artifact.sha256 != expected_sha256
    {
        return Err(format!(
            "native worker {label} identity differs from retained fixture: observed \
             {artifact:?}; expected path={}, length={expected_length}, sha256={expected_sha256}",
            expected_path.display()
        ));
    }
    Ok(())
}

fn validate_runtime_execution(artifact: &NativeWorkerArtifact) -> Result<(), String> {
    let expected_timestep = crate::scenario::fixed_timestep_seconds(
        FixedTimestep::parse("1/60").map_err(|error| error.to_string())?,
    )?;
    if artifact.runtime.fixed_timestep_seconds_bits != expected_timestep.to_bits()
        || artifact.runtime.entered_frame != 0
        || artifact.runtime.completed_frame != 2
    {
        return Err(format!(
            "native worker did not execute the reviewed two-frame runtime boundary: {:?}",
            artifact.runtime
        ));
    }
    Ok(())
}

fn require_absent(path: &Path, label: &str) -> Result<(), String> {
    match path.symlink_metadata() {
        Ok(_) => Err(format!("{label} already exists at {}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("inspect {label} {}: {error}", path.display())),
    }
}

fn process_diagnostic(status: ExitStatus, stdout: &[u8], stderr: &[u8]) -> String {
    let stderr_text = String::from_utf8_lossy(stderr);
    let classification = if stderr_text.contains("misaligned pointer dereference")
        && stderr_text.contains("despawn_recursive")
    {
        "misaligned pointer dereference during recursive despawn"
    } else {
        "worker exited before publishing the canonical lifecycle result"
    };
    format!(
        "{classification}; status={status}; stdout-sha256={}; stderr-sha256={}",
        hash_bytes(stdout),
        hash_bytes(stderr)
    )
}

pub(super) fn aborted_trace_observation(status: ExitStatus, diagnostic: &str) -> String {
    format!("native worker {status}: {diagnostic}")
}

pub(super) fn completed_trace_observation(artifact: &NativeWorkerArtifact) -> String {
    if artifact.result.trace.is_empty() {
        trace_projection(&[])
    } else {
        artifact.result.trace.clone()
    }
}

fn count_native_script_failures(stderr: &[u8]) -> u64 {
    String::from_utf8_lossy(stderr)
        .lines()
        .filter(|line| {
            line.contains("acacia-script-rs: script `") && line.contains(" panicked in ")
        })
        .count() as u64
}
