use std::{
    cell::RefCell,
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use super::*;
use crate::executable_artifact::lock_test_environment;
use crate::{
    AcceptanceEnvironment, AcceptanceWorld, AutomationMode, CapabilityPreflightOutcome,
    CapabilityProbeLease, ExecutionTarget, FeatureCorpusSnapshot, ProcessContainmentGuarantee,
    ReviewedFeatureCorpus, ReviewedGpuAssertion, ScenarioExecutionId,
    collect_host_capability_probes, contract::runner_capability,
    preflight_runner_capability_environment,
};

struct EnvironmentGuard {
    previous: Vec<(&'static str, Option<OsString>)>,
}

impl EnvironmentGuard {
    fn install(worker: &Path) -> Self {
        let worker_variable =
            crate::executable_artifact::ExecutableRole::AcceptanceTest.environment_variable();
        let variables = [
            (worker_variable, worker.as_os_str().to_owned()),
            (crate::GPU_CAPABILITY_ENV, OsString::from("1")),
        ];
        let previous = variables
            .iter()
            .map(|(name, value)| {
                let prior = std::env::var_os(name);
                // FIXME: Audit that the environment access only happens in single-threaded code.
                unsafe { std::env::set_var(name, value) };
                (*name, prior)
            })
            .collect();
        Self { previous }
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        for (name, previous) in self.previous.iter().rev() {
            if let Some(previous) = previous {
                // FIXME: Audit that the environment access only happens in single-threaded code.
                unsafe { std::env::set_var(name, previous) };
            } else {
                // FIXME: Audit that the environment access only happens in single-threaded code.
                unsafe { std::env::remove_var(name) };
            }
        }
    }
}

#[test]
fn reviewed_gpu_scenarios_record_the_exact_catalog_evidence() {
    let _environment_lock = lock_test_environment();
    let worker_root = tempfile::tempdir().unwrap();
    let worker = exact_worker_copy(worker_root.path());
    let _environment = EnvironmentGuard::install(&worker);
    let Some(gpu) = available_gpu_lease() else {
        return;
    };
    let reviewed = reviewed_corpus();

    let quadrant = execute(
        &reviewed,
        "gpu-quadrant-readback-001",
        &gpu,
        &[
            ReviewedGpuAssertion::ReadbackLayout,
            ReviewedGpuAssertion::ActivePixels,
            ReviewedGpuAssertion::PaddingIntegrity,
        ],
    );
    assert_eq!(
        quadrant,
        BTreeMap::from([
            ("readback.width".to_owned(), ObservationValue::U64(8)),
            ("readback.height".to_owned(), ObservationValue::U64(6)),
            (
                "readback.row-layout".to_owned(),
                text("tight rows and 256-byte-aligned padded rows"),
            ),
            (
                "readback.active-pixels".to_owned(),
                text("every RGBA8 pixel equals the independent CPU quadrant reference"),
            ),
            (
                "tight.trailing-byte-count".to_owned(),
                ObservationValue::U64(0),
            ),
            (
                "padded.padding-bytes".to_owned(),
                text("every padding byte in each padded row retains the sentinel value"),
            ),
        ])
    );

    let resize = execute(
        &reviewed,
        "gpu-resize-integrity-001",
        &gpu,
        &[
            ReviewedGpuAssertion::ReplacementIdentity,
            ReviewedGpuAssertion::ReplacementPixels,
            ReviewedGpuAssertion::NoStaleBytes,
        ],
    );
    assert_eq!(
        resize,
        BTreeMap::from([
            ("released-handle.state".to_owned(), text("invalid")),
            (
                "replacement-handle.identity".to_owned(),
                text("distinct from the released handle"),
            ),
            ("replacement.width".to_owned(), ObservationValue::U64(7)),
            ("replacement.height".to_owned(), ObservationValue::U64(2)),
            (
                "replacement.active-pixels".to_owned(),
                text("exactly 7 by 2 blue RGBA8 pixels"),
            ),
            (
                "replacement.old-row-count".to_owned(),
                ObservationValue::U64(0),
            ),
            (
                "replacement.red-pixel-count".to_owned(),
                ObservationValue::U64(0),
            ),
            (
                "replacement.tight-tail-byte-count".to_owned(),
                ObservationValue::U64(0),
            ),
            (
                "replacement.padding-byte-change-count".to_owned(),
                ObservationValue::U64(0),
            ),
        ])
    );
}

fn execute(
    reviewed: &ReviewedFeatureCorpus,
    scenario_id: &str,
    gpu: &CapabilityProbeLease,
    assertions: &[ReviewedGpuAssertion],
) -> BTreeMap<String, ObservationValue> {
    let (mut world, drafts) = reviewed_gpu_world(reviewed, scenario_id, gpu);
    world.prepare_reviewed_gpu_given().unwrap();
    world.execute_reviewed_gpu_when().unwrap();
    for assertion in assertions {
        world.record_reviewed_gpu_then(*assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());

    let drafts = drafts.borrow();
    assert_eq!(drafts.len(), 1);
    assert!(drafts[0].negative_controls.is_empty());
    drafts[0]
        .observations
        .iter()
        .map(|observation| {
            (
                observation.id().as_str().to_owned(),
                observation.value().clone(),
            )
        })
        .collect()
}

fn reviewed_gpu_world(
    reviewed: &ReviewedFeatureCorpus,
    scenario_id: &str,
    gpu: &CapabilityProbeLease,
) -> (AcceptanceWorld, Rc<RefCell<Vec<ScenarioCompletionDraft>>>) {
    let metadata = reviewed
        .metadata()
        .iter()
        .find(|metadata| metadata.scenario_id.as_str() == scenario_id)
        .unwrap()
        .clone();
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let authority = reviewed.evidence_authority(&execution_id).unwrap();
    let decision = capability_decision(execution_id.clone(), gpu);
    let drafts = Rc::new(RefCell::new(Vec::new()));
    let sink_drafts = Rc::clone(&drafts);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, _| {
        sink_drafts.borrow_mut().push(draft);
        Ok(())
    });
    let plan = ScenarioPlan::new(execution_id, metadata, authority, None, decision, sink).unwrap();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    (world, drafts)
}

fn capability_decision(
    execution_id: ScenarioExecutionId,
    gpu: &CapabilityProbeLease,
) -> CapabilityExecutionDecision {
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "reviewed-gpu-containment",
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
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
    let preflight = preflight_runner_capability_environment(&[requirement], &probes);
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

fn reviewed_corpus() -> ReviewedFeatureCorpus {
    let repository_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let snapshot = FeatureCorpusSnapshot::capture(
        repository_root.join("crates/acacia-acceptance/tests/features"),
    )
    .unwrap();
    crate::checked_in_scenario_catalog()
        .review(&repository_root, snapshot)
        .unwrap()
}

fn exact_worker_copy(parent: &Path) -> PathBuf {
    let source = std::env::current_exe().unwrap().canonicalize().unwrap();
    let destination =
        parent.join(crate::executable_artifact::ExecutableRole::AcceptanceTest.file_name());
    fs::copy(source, &destination).unwrap();
    destination.canonicalize().unwrap()
}

fn text(value: &str) -> ObservationValue {
    ObservationValue::Text(value.to_owned())
}
