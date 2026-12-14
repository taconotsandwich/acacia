use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use super::*;
use crate::executable_artifact::{ExecutableLocations, ExecutableRole, acceptance_test_worker};
use crate::{
    AcceptanceEnvironment, AcceptanceWorld, AutomationMode, CapabilityPreflightOutcome, CapabilityProbeLease,
    ExecutionTarget, GPU_CAPABILITY_ENV, ProcessContainmentGuarantee, ReviewedGpuAssertion, ScenarioExecutionId,
    collect_host_capability_probes,
    host_probe::{preflight_runner_capability_values, runner_capability},
    load_features, parse_feature_metadata,
};

#[test]
fn reviewed_gpu_scenarios_verify_readback_and_resize_contracts() {
    let worker_root = tempfile::tempdir().unwrap();
    let worker = exact_worker_copy(worker_root.path());
    let Some(gpu) = available_gpu_lease() else {
        return;
    };
    let metadata = feature_metadata();

    execute(
        &metadata,
        "gpu-quadrant-readback-001",
        &gpu,
        &worker,
        &[
            ReviewedGpuAssertion::ReadbackLayout,
            ReviewedGpuAssertion::ActivePixels,
            ReviewedGpuAssertion::PaddingIntegrity,
        ],
    );

    execute(
        &metadata,
        "gpu-resize-integrity-001",
        &gpu,
        &worker,
        &[
            ReviewedGpuAssertion::ReplacementIdentity,
            ReviewedGpuAssertion::ReplacementPixels,
            ReviewedGpuAssertion::NoStaleBytes,
        ],
    );
}

fn execute(
    all_metadata: &[ScenarioMetadata],
    scenario_id: &str,
    gpu: &CapabilityProbeLease,
    worker: &Path,
    assertions: &[ReviewedGpuAssertion],
) {
    let mut world = reviewed_gpu_world(all_metadata, scenario_id, gpu, worker);
    world.prepare_reviewed_gpu_given().unwrap();
    world.execute_reviewed_gpu_when().unwrap();
    for assertion in assertions {
        world.record_reviewed_gpu_then(*assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());
}

fn reviewed_gpu_world(
    all_metadata: &[ScenarioMetadata],
    scenario_id: &str,
    gpu: &CapabilityProbeLease,
    worker: &Path,
) -> AcceptanceWorld {
    let metadata = all_metadata
        .iter()
        .find(|metadata| metadata.scenario_id.as_str() == scenario_id)
        .unwrap()
        .clone();
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let decision = capability_decision(execution_id.clone(), gpu);
    let plan = ScenarioPlan::new(execution_id, metadata, None, decision).unwrap();
    crate::initialize_editor_registry();
    let mut world = AcceptanceWorld::default();
    world.scope.cleanup_resources = ScenarioAdapterResources::with_executables(
        ExecutableLocations::default().with(ExecutableRole::AcceptanceTest, worker),
    );
    world.scope.install(plan).unwrap();
    world
}

fn capability_decision(execution_id: ScenarioExecutionId, gpu: &CapabilityProbeLease) -> CapabilityExecutionDecision {
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("reviewed-gpu-containment", || {
            Some(ProcessContainmentGuarantee::CompleteDescendantTree)
        });
    CapabilityExecutionDecision::for_test(
        execution_id,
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
        (name == GPU_CAPABILITY_ENV).then(|| OsString::from("1"))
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

fn feature_metadata() -> Vec<ScenarioMetadata> {
    let features = load_features(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features")).unwrap();
    parse_feature_metadata(&features).unwrap()
}

fn exact_worker_copy(parent: &Path) -> PathBuf {
    let source = acceptance_test_worker();
    let destination = parent.join(ExecutableRole::AcceptanceTest.file_name());
    fs::copy(source, &destination).unwrap();
    destination.canonicalize().unwrap()
}
