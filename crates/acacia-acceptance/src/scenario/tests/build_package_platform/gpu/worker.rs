use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::{
    gpu_lease, required_gpu_decision, run_gpu_quadrant_readback_scenario,
    run_gpu_quadrant_readback_with_lease, run_gpu_resize_integrity_scenario, run_with_gpu_lease,
    GpuReadbackAdapter, QuadrantReadbackObservation, ResizeReadbackObservation, TextureUsages,
    FAILURE_CONTROL, RESIZE_BEFORE_HEIGHT, RESIZE_BEFORE_WIDTH, WHITE,
};
use crate::scenario::tests::build_package_platform::process::read_bounded_regular_file;
use crate::{
    bounded_process::{display_output, run_bounded},
    collect_host_capability_probes,
    contract::runner_capability,
    executable_artifact::ExecutableFileIdentity,
    preflight_runner_capability_environment, validate_runner_capability_declaration_environment,
    AcceptanceEnvironment, AutomationMode, CapabilityPreflightOutcome, CapabilityPreflightStatus,
    CapabilityProbeLease, ExecutionTarget, ScenarioCapability,
};

mod formal;

pub(super) use formal::{run_formal_gpu_worker, FormalGpuWorkerOutcome};

const RESULT_SCHEMA: &str = "acacia-gpu-worker-result";
const RESULT_VERSION: u32 = 1;
const RESULT_LIMIT: u64 = 64 * 1024;
const EXPECTED_GPU_PROBE_ID: &str = "gpu-device";
const WORKER_CASE_ENV: &str = "ACACIA_ACCEPTANCE_C11_GPU_WORKER_CASE";
const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_C11_GPU_WORKER_RESULT";
const WORKER_HELPER: &str =
    "scenario::tests::build_package_platform::gpu::worker::gpu_readback_worker";
const WORKER_TIMEOUT: Duration = Duration::from_secs(60);
const ROOT_ATTEMPTS: usize = 128;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum GpuWorkerCase {
    QuadrantReadback,
    ResizeIntegrity,
    FailureCleanup,
    TimeoutControl,
}

impl GpuWorkerCase {
    const fn as_str(self) -> &'static str {
        match self {
            Self::QuadrantReadback => "quadrant-readback",
            Self::ResizeIntegrity => "resize-integrity",
            Self::FailureCleanup => "failure-cleanup",
            Self::TimeoutControl => "timeout-control",
        }
    }

    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "quadrant-readback" => Ok(Self::QuadrantReadback),
            "resize-integrity" => Ok(Self::ResizeIntegrity),
            "failure-cleanup" => Ok(Self::FailureCleanup),
            "timeout-control" => Ok(Self::TimeoutControl),
            other => Err(format!("unknown C11 GPU worker case `{other}`")),
        }
    }

    const fn formal_scenario_id(self) -> Option<&'static str> {
        match self {
            Self::QuadrantReadback => Some("gpu-quadrant-readback-001"),
            Self::ResizeIntegrity => Some("gpu-resize-integrity-001"),
            Self::FailureCleanup | Self::TimeoutControl => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GpuWorkerArtifact {
    schema: String,
    version: u32,
    case: GpuWorkerCase,
    probe_id: String,
    result: GpuWorkerResult,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum NonformalGpuWorkerOutcome {
    Completed(GpuWorkerArtifact),
    Unavailable(CapabilityPreflightOutcome),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum GpuWorkerResult {
    QuadrantReadback {
        observation: QuadrantReadbackObservation,
    },
    ResizeIntegrity {
        observation: ResizeReadbackObservation,
    },
    FailureCleanup {
        injected_failure: String,
        followup: QuadrantReadbackObservation,
    },
}

impl GpuWorkerArtifact {
    pub(super) fn quadrant_readback(&self) -> Result<&QuadrantReadbackObservation, String> {
        match &self.result {
            GpuWorkerResult::QuadrantReadback { observation } => Ok(observation),
            other => Err(format!(
                "GPU worker returned {other:?} instead of quadrant readback"
            )),
        }
    }

    pub(super) fn resize_readback(&self) -> Result<&ResizeReadbackObservation, String> {
        match &self.result {
            GpuWorkerResult::ResizeIntegrity { observation } => Ok(observation),
            other => Err(format!(
                "GPU worker returned {other:?} instead of resize integrity"
            )),
        }
    }

    pub(super) fn failure_cleanup(&self) -> Result<(&str, &QuadrantReadbackObservation), String> {
        match &self.result {
            GpuWorkerResult::FailureCleanup {
                injected_failure,
                followup,
            } => Ok((injected_failure, followup)),
            other => Err(format!(
                "GPU worker returned {other:?} instead of failure cleanup"
            )),
        }
    }

    fn validate(&self, expected_case: GpuWorkerCase) -> Result<(), String> {
        if self.schema != RESULT_SCHEMA {
            return Err(format!(
                "GPU worker schema `{}` is not `{RESULT_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != RESULT_VERSION {
            return Err(format!(
                "GPU worker schema version {} is not {RESULT_VERSION}",
                self.version
            ));
        }
        if self.case != expected_case {
            return Err(format!(
                "GPU worker returned {:?} for {expected_case:?}",
                self.case
            ));
        }
        if self.probe_id != EXPECTED_GPU_PROBE_ID {
            return Err(format!(
                "GPU worker retained probe `{}` instead of `{EXPECTED_GPU_PROBE_ID}`",
                self.probe_id
            ));
        }
        let result_matches = matches!(
            (self.case, &self.result),
            (
                GpuWorkerCase::QuadrantReadback,
                GpuWorkerResult::QuadrantReadback { .. }
            ) | (
                GpuWorkerCase::ResizeIntegrity,
                GpuWorkerResult::ResizeIntegrity { .. }
            ) | (
                GpuWorkerCase::FailureCleanup,
                GpuWorkerResult::FailureCleanup { .. }
            )
        );
        if !result_matches {
            return Err(format!(
                "GPU worker case {:?} does not match result {:?}",
                self.case, self.result
            ));
        }
        Ok(())
    }
}

pub(super) fn run_nonformal_gpu_worker(
    case: GpuWorkerCase,
) -> Result<NonformalGpuWorkerOutcome, String> {
    if case.formal_scenario_id().is_some() {
        return Err(format!(
            "GPU worker case `{}` requires formal capability preflight",
            case.as_str()
        ));
    }
    let preflight = nonformal_gpu_preflight()?;
    match preflight.status() {
        CapabilityPreflightStatus::Available => {
            let CapabilityPreflightOutcome::Available { probe, .. } = &preflight else {
                return Err("available non-formal GPU preflight lost its lease".to_owned());
            };
            probe
                .gpu_device()
                .map_err(|error| format!("validate retained non-formal GPU lease: {error}"))?;
            run_gpu_worker_with_timeout(case, WORKER_TIMEOUT)
                .map(NonformalGpuWorkerOutcome::Completed)
        }
        CapabilityPreflightStatus::Unavailable => {
            Ok(NonformalGpuWorkerOutcome::Unavailable(preflight))
        }
        CapabilityPreflightStatus::Failed => Err(format!(
            "non-formal GPU preflight failed before worker spawn: {preflight:#?}"
        )),
    }
}

fn run_gpu_worker_with_timeout(
    case: GpuWorkerCase,
    timeout: Duration,
) -> Result<GpuWorkerArtifact, String> {
    let mut invocation = GpuWorkerInvocation::new()?;
    let result = invocation.run(case, timeout);
    let cleanup = invocation.finish();
    match (result, cleanup) {
        (Ok(artifact), Ok(())) => Ok(artifact),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(cleanup)) => Err(cleanup),
        (Err(error), Err(cleanup)) => Err(format!("{error}; cleanup also failed: {cleanup}")),
    }
}

struct GpuWorkerInvocation {
    root: PathBuf,
    result_path: PathBuf,
    executable: ExecutableFileIdentity,
    finished: bool,
}

impl GpuWorkerInvocation {
    fn new() -> Result<Self, String> {
        let executable = ExecutableFileIdentity::capture(
            env::current_exe().map_err(|error| format!("resolve GPU worker host: {error}"))?,
        )
        .map_err(|error| format!("capture GPU worker host: {error}"))?;
        let root = create_worker_root()?;
        let result_path = root.join("gpu-worker-result.json");
        Ok(Self {
            root,
            result_path,
            executable,
            finished: false,
        })
    }

    fn run(&mut self, case: GpuWorkerCase, timeout: Duration) -> Result<GpuWorkerArtifact, String> {
        let mut command = Command::new(self.executable.canonical_path());
        command
            .args([
                "--exact",
                WORKER_HELPER,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(WORKER_CASE_ENV, case.as_str())
            .env(WORKER_RESULT_ENV, &self.result_path)
            .stdin(Stdio::null());
        let output = run_bounded(
            &mut command,
            &format!("C11 GPU {} worker", case.as_str()),
            timeout,
        )?;
        if !output.status.success() {
            return Err(format!(
                "C11 GPU {} worker failed with {}; stdout: {}; stderr: {}",
                case.as_str(),
                output.status,
                display_output(&output.stdout),
                display_output(&output.stderr)
            ));
        }
        read_result(&self.result_path, case)
    }

    fn finish(&mut self) -> Result<(), String> {
        if self.finished {
            return Err("GPU worker invocation finished more than once".to_owned());
        }
        let mut failures = Vec::new();
        if let Err(error) = self.executable.validate_unchanged() {
            failures.push(format!("GPU worker host changed: {error}"));
        }
        if let Err(error) = fs::remove_dir_all(&self.root) {
            failures.push(format!(
                "remove GPU worker root {}: {error}",
                self.root.display()
            ));
        }
        if self.root.exists() {
            failures.push(format!(
                "GPU worker root remains at {}",
                self.root.display()
            ));
        }
        self.finished = true;
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

impl Drop for GpuWorkerInvocation {
    fn drop(&mut self) {
        if !self.finished {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

fn create_worker_root() -> Result<PathBuf, String> {
    for _ in 0..ROOT_ATTEMPTS {
        let sequence = NEXT_ROOT.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!(
            "acacia-acceptance-gpu-worker-{}-{sequence}",
            std::process::id()
        ));
        match fs::create_dir(&root) {
            Ok(()) => return Ok(root),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("create GPU worker root: {error}")),
        }
    }
    Err("no unique GPU worker root was available".to_owned())
}

fn read_result(path: &Path, expected_case: GpuWorkerCase) -> Result<GpuWorkerArtifact, String> {
    let bytes = read_bounded_regular_file(path, RESULT_LIMIT, "GPU worker result")?;
    if bytes.is_empty() {
        return Err(format!(
            "GPU worker result must have size 1..={RESULT_LIMIT}, observed 0"
        ));
    }
    decode_result(&bytes, expected_case)
}

fn decode_result(bytes: &[u8], expected_case: GpuWorkerCase) -> Result<GpuWorkerArtifact, String> {
    let artifact = serde_json::from_slice::<GpuWorkerArtifact>(bytes)
        .map_err(|error| format!("decode GPU worker result: {error}"))?;
    let canonical = serde_json::to_vec(&artifact)
        .map_err(|error| format!("canonicalize GPU worker result: {error}"))?;
    if canonical != bytes {
        return Err("GPU worker result is not canonical JSON".to_owned());
    }
    artifact.validate(expected_case)?;
    Ok(artifact)
}

fn publish_result(path: &Path, artifact: &GpuWorkerArtifact) -> Result<(), String> {
    let bytes = serde_json::to_vec(artifact)
        .map_err(|error| format!("serialize GPU worker result: {error}"))?;
    if bytes.is_empty() || bytes.len() as u64 > RESULT_LIMIT {
        return Err(format!(
            "GPU worker result size {} is outside 1..={RESULT_LIMIT}",
            bytes.len()
        ));
    }
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("create GPU worker result: {error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("persist GPU worker result: {error}"))
}

fn execute_worker(case: GpuWorkerCase) -> Result<GpuWorkerArtifact, String> {
    match case.formal_scenario_id() {
        Some(scenario_id) => execute_formal_worker(case, scenario_id),
        None => execute_nonformal_worker(case),
    }
}

fn execute_formal_worker(
    case: GpuWorkerCase,
    scenario_id: &str,
) -> Result<GpuWorkerArtifact, String> {
    let decision = required_gpu_decision(scenario_id)?;
    formal::validate_formal_gpu_decision(case, &decision)?;
    if !decision.qualifies_execution() {
        return Err(format!(
            "formal GPU capability changed to {:?} after parent preflight: {:#?}",
            decision.status(),
            decision.outcomes()
        ));
    }
    let lease = gpu_lease(&decision)?;
    let result = match case {
        GpuWorkerCase::QuadrantReadback => GpuWorkerResult::QuadrantReadback {
            observation: run_gpu_quadrant_readback_scenario(&decision)?,
        },
        GpuWorkerCase::ResizeIntegrity => GpuWorkerResult::ResizeIntegrity {
            observation: run_gpu_resize_integrity_scenario(&decision)?,
        },
        GpuWorkerCase::FailureCleanup | GpuWorkerCase::TimeoutControl => {
            return Err(format!(
                "non-formal GPU case `{}` entered formal execution",
                case.as_str()
            ));
        }
    };
    validated_artifact(case, lease.probe_id(), result)
}

fn execute_nonformal_worker(case: GpuWorkerCase) -> Result<GpuWorkerArtifact, String> {
    if case != GpuWorkerCase::FailureCleanup {
        return Err(format!(
            "non-formal GPU case `{}` has no executable local exercise",
            case.as_str()
        ));
    }
    let lease = required_nonformal_gpu_lease()?;
    let failure = run_with_gpu_lease(&lease, |adapter: &mut GpuReadbackAdapter| {
        let retained_until_close = adapter.create_texture(
            "c11 failure-path cleanup control",
            RESIZE_BEFORE_WIDTH,
            RESIZE_BEFORE_HEIGHT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        adapter.clear_texture(retained_until_close, WHITE)?;
        Err::<(), String>(FAILURE_CONTROL.to_owned())
    })
    .expect_err("injected GPU adapter failure must remain observable");
    if failure != FAILURE_CONTROL {
        return Err(format!(
            "GPU failure control returned `{failure}`, expected `{FAILURE_CONTROL}`"
        ));
    }
    let result = GpuWorkerResult::FailureCleanup {
        injected_failure: failure,
        followup: run_gpu_quadrant_readback_with_lease(&lease)?,
    };
    validated_artifact(case, lease.probe_id(), result)
}

fn validated_artifact(
    case: GpuWorkerCase,
    probe_id: &str,
    result: GpuWorkerResult,
) -> Result<GpuWorkerArtifact, String> {
    let artifact = GpuWorkerArtifact {
        schema: RESULT_SCHEMA.to_owned(),
        version: RESULT_VERSION,
        case,
        probe_id: probe_id.to_owned(),
        result,
    };
    artifact.validate(case)?;
    Ok(artifact)
}

fn required_nonformal_gpu_lease() -> Result<CapabilityProbeLease, String> {
    match nonformal_gpu_preflight()? {
        CapabilityPreflightOutcome::Available { probe, .. } => Ok(probe),
        CapabilityPreflightOutcome::Unavailable { reason, .. } => Err(format!(
            "non-formal GPU capability became unavailable after parent preflight: {reason:?}"
        )),
        CapabilityPreflightOutcome::Failed { reason, .. } => Err(format!(
            "non-formal GPU capability probe failed after parent preflight: {reason:?}"
        )),
    }
}

fn nonformal_gpu_preflight() -> Result<CapabilityPreflightOutcome, String> {
    let requirement = runner_capability(ScenarioCapability::Gpu);
    let declared = validate_runner_capability_declaration_environment(requirement)
        .is_ok()
        .then_some(requirement)
        .into_iter()
        .collect::<Vec<_>>();
    let probes = collect_host_capability_probes(
        &declared,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
    )
    .map_err(|error| format!("collect non-formal GPU capability: {error}"))?;
    let preflight = preflight_runner_capability_environment(&[requirement], &probes);
    let [outcome] = preflight.outcomes() else {
        return Err(format!(
            "non-formal GPU preflight returned {} outcomes instead of one",
            preflight.outcomes().len()
        ));
    };
    Ok(outcome.clone())
}

#[test]
#[ignore = "subprocess helper selected exactly by the bounded parent"]
fn gpu_readback_worker() {
    let Some(case) = env::var_os(WORKER_CASE_ENV) else {
        return;
    };
    let case = GpuWorkerCase::parse(&case.to_string_lossy()).expect("parse GPU worker case");
    if case == GpuWorkerCase::TimeoutControl {
        thread::sleep(Duration::from_secs(30));
        return;
    }
    let result_path = env::var_os(WORKER_RESULT_ENV)
        .map(PathBuf::from)
        .expect("GPU worker result path must be installed");
    let artifact = execute_worker(case).expect("execute bounded GPU worker");
    publish_result(&result_path, &artifact).expect("publish bounded GPU worker result");
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn bounded_gpu_worker_timeout_is_force_killed_reaped_and_cleaned() {
        let started = Instant::now();
        let error =
            run_gpu_worker_with_timeout(GpuWorkerCase::TimeoutControl, Duration::from_millis(200))
                .expect_err("timeout worker must not complete");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(error.contains("timed out after 200 ms"), "{error}");
        assert!(!error.contains("cleanup also failed"), "{error}");
    }

    #[test]
    fn gpu_worker_artifact_rejects_noncanonical_and_wrong_case_results() {
        let artifact = fixture_artifact();
        let canonical = serde_json::to_vec(&artifact).unwrap();
        assert_eq!(
            decode_result(&canonical, GpuWorkerCase::QuadrantReadback).unwrap(),
            artifact
        );

        let mut noncanonical = canonical;
        noncanonical.push(b'\n');
        assert_eq!(
            decode_result(&noncanonical, GpuWorkerCase::QuadrantReadback).unwrap_err(),
            "GPU worker result is not canonical JSON"
        );
        assert!(decode_result(
            &serde_json::to_vec(&artifact).unwrap(),
            GpuWorkerCase::ResizeIntegrity
        )
        .unwrap_err()
        .contains("returned QuadrantReadback"));
    }

    #[test]
    fn gpu_worker_result_publication_never_replaces_an_existing_entry() {
        let root = tempfile::tempdir().unwrap();
        let result = root.path().join("result.json");
        std::fs::write(&result, b"retained").unwrap();
        let error = publish_result(&result, &fixture_artifact()).unwrap_err();
        assert!(error.contains("create GPU worker result"), "{error}");
        assert_eq!(std::fs::read(&result).unwrap(), b"retained");
    }

    fn fixture_artifact() -> GpuWorkerArtifact {
        GpuWorkerArtifact {
            schema: RESULT_SCHEMA.to_owned(),
            version: RESULT_VERSION,
            case: GpuWorkerCase::QuadrantReadback,
            probe_id: EXPECTED_GPU_PROBE_ID.to_owned(),
            result: GpuWorkerResult::QuadrantReadback {
                observation: QuadrantReadbackObservation {
                    tight: projection(),
                    padded: projection(),
                },
            },
        }
    }

    fn projection() -> super::super::Rgba8ReadbackProjection {
        super::super::Rgba8ReadbackProjection {
            width: 1,
            height: 1,
            bytes_per_row: 4,
            bytes: vec![1, 2, 3, 4],
        }
    }
}
