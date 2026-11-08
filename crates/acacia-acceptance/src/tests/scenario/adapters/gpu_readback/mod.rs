use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use super::*;
use crate::executable_artifact::ExecutableLocations;
use crate::{
    AcceptanceEnvironment, AutomationMode, CapabilityPreflightOutcome, ExecutionTarget,
    GherkinScenarioId, ProcessContainmentGuarantee, ScenarioExecutionId, ScenarioProcessRegistry,
    collect_host_capability_probes,
    contract::{preflight_runner_capability_values, runner_capability},
    qualify_quadrant_readback, qualify_resize_readback,
    scenario::reviewed_gpu::{GpuWorkerCase, GpuWorkerResult},
};

const WORKER_TIMEOUT: Duration = Duration::from_secs(60);

#[test]
fn adapter_hosts_and_runs_both_exact_gpu_workers() {
    let worker_root = tempfile::tempdir().unwrap();
    let worker = exact_worker_copy(worker_root.path());
    let Some(gpu) = available_gpu_lease() else {
        return;
    };

    for (scenario_id, case) in [
        ("gpu-quadrant-readback-001", GpuWorkerCase::QuadrantReadback),
        ("gpu-resize-integrity-001", GpuWorkerCase::ResizeIntegrity),
    ] {
        run_owned_worker(scenario_id, case, &gpu, &worker);
    }
}

#[test]
fn adapter_rejects_unconsumed_controls_and_missing_leases() {
    let scenario = tempfile::tempdir().unwrap();
    let scenario_root = scenario.path().canonicalize().unwrap();
    let filesystem_root = scenario_root.join("project");
    fs::create_dir(&filesystem_root).unwrap();
    let decision = CapabilityExecutionDecision::for_test(
        ScenarioExecutionId::ordinary(
            GherkinScenarioId::parse("gpu-adapter-control-test-001").unwrap(),
        ),
        Vec::new(),
    );

    let error = GpuReadbackAdapter::install(
        ClockControl::Fixed(crate::FixedTimestep::parse("1/60").unwrap()),
        RandomnessControl::None,
        &filesystem_root,
        &scenario_root,
        &decision,
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert_eq!(error, "gpu-readback has no clock consumer or readback");

    let error = GpuReadbackAdapter::install(
        ClockControl::None,
        RandomnessControl::Seed(7),
        &filesystem_root,
        &scenario_root,
        &decision,
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "gpu-readback has no random-seed consumer or readback"
    );

    let error = GpuReadbackAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &filesystem_root,
        &scenario_root,
        &decision,
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert!(error.contains("exactly one GPU"), "{error}");
}

fn run_owned_worker(
    scenario_id: &str,
    case: GpuWorkerCase,
    gpu: &CapabilityProbeLease,
    worker: &Path,
) {
    let scenario = tempfile::tempdir().unwrap();
    let scenario_root = scenario.path().canonicalize().unwrap();
    let filesystem_root = scenario_root.join("project");
    fs::create_dir(&filesystem_root).unwrap();
    let mut resources = ScenarioAdapterResources::with_executables(
        ExecutableLocations::default().with(ExecutableRole::AcceptanceTest, worker),
    );
    let adapter = GpuReadbackAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &filesystem_root,
        &scenario_root,
        &capability_decision(scenario_id, gpu),
        &mut resources,
    )
    .unwrap();
    assert_eq!(
        adapter.installation().adapter(),
        ScenarioAdapter::GpuReadback
    );
    assert_eq!(
        adapter.installation().filesystem_root(),
        filesystem_root.as_path()
    );

    let mut invocation = adapter.worker_invocation(case).unwrap();
    let mut processes = ScenarioProcessRegistry::default();
    let process = processes
        .spawn(
            format!("gpu-{}-worker", case.as_str()),
            &mut invocation.command,
        )
        .unwrap();
    let status = processes.wait_for_exit(process, WORKER_TIMEOUT).unwrap();
    let artifact = adapter.complete_worker(&invocation, status).unwrap();
    assert_eq!(artifact.case(), case);
    match artifact.result() {
        GpuWorkerResult::QuadrantReadback { observation } => {
            qualify_quadrant_readback(observation).unwrap();
        }
        GpuWorkerResult::ResizeIntegrity { observation } => {
            qualify_resize_readback(observation).unwrap();
        }
    }

    let terminate = processes.terminate_all();
    assert!(terminate.failures.is_empty(), "{:?}", terminate.failures);
    let reap = processes.reap_all();
    assert!(reap.failures.is_empty(), "{:?}", reap.failures);
    assert!(processes.all_reaped());
    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
}

fn capability_decision(
    scenario_id: &str,
    gpu: &CapabilityProbeLease,
) -> CapabilityExecutionDecision {
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        format!("gpu-{scenario_id}-containment"),
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
    CapabilityExecutionDecision::for_test(
        ScenarioExecutionId::ordinary(GherkinScenarioId::parse(scenario_id).unwrap()),
        vec![
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::Gpu),
                probe: gpu.clone(),
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            },
        ],
    )
}

fn available_gpu_lease() -> Option<CapabilityProbeLease> {
    let requirement = runner_capability(ScenarioCapability::Gpu);
    let probes = collect_host_capability_probes(
        &[requirement],
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Gpu),
    )
    .unwrap();
    let preflight = preflight_runner_capability_values(&[requirement], &probes, |name| {
        (name == GPU_CAPABILITY_ENV).then(|| OsString::from(GPU_CAPABILITY_ENV_VALUE))
    });
    let [outcome] = preflight.outcomes() else {
        panic!("GPU preflight must contain one outcome");
    };
    match outcome {
        CapabilityPreflightOutcome::Available { probe, .. } => Some(probe.clone()),
        CapabilityPreflightOutcome::Unavailable { .. } => None,
        CapabilityPreflightOutcome::Failed { reason, .. } => {
            panic!("GPU capability probe failed: {reason:?}")
        }
    }
}

fn exact_worker_copy(parent: &Path) -> PathBuf {
    let source = std::env::current_exe().unwrap().canonicalize().unwrap();
    let destination = parent.join(ExecutableRole::AcceptanceTest.file_name());
    fs::copy(source, &destination).unwrap();
    destination.canonicalize().unwrap()
}
