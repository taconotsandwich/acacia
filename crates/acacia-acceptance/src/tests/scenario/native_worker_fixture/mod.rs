use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::{
    CapabilityPreflightOutcome, ProcessContainmentGuarantee, ScenarioExecutionId, ScenarioId,
    host_probe::runner_capability,
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TestRoot {
    root: PathBuf,
    scenario_root: PathBuf,
    workspace_root: PathBuf,
    worker: PathBuf,
}

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-native-worker-fixture-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let source_root = root.join("source");
        let scenario_root = root.join("scenario");
        let workspace_root = scenario_root.join("project");
        fs::create_dir_all(&source_root).unwrap();
        fs::create_dir_all(&workspace_root).unwrap();
        let worker = source_root.join("native-worker");
        fs::write(&worker, b"reviewed acceptance test executable").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let mut permissions = worker.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&worker, permissions).unwrap();
        }
        Self {
            root: root.canonicalize().unwrap(),
            scenario_root: scenario_root.canonicalize().unwrap(),
            workspace_root: workspace_root.canonicalize().unwrap(),
            worker: worker.canonicalize().unwrap(),
        }
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(ScenarioId::parse("native-worker-fixture-test-001").unwrap());
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
        Some(ProcessContainmentGuarantee::CompleteDescendantTree)
    });
    CapabilityExecutionDecision::for_test(
        execution_id,
        vec![CapabilityPreflightOutcome::Available {
            requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
            probe: containment,
        }],
    )
}

#[test]
fn fixture_retains_and_revalidates_exact_worker_artifact() {
    let fixture = TestRoot::new();
    let decision = capability_decision();
    let mut resources = ScenarioAdapterResources::default();

    let adapter = NativeWorkerFixture::install_with_executable(
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        fixture.worker.clone(),
        &mut resources,
    )
    .unwrap();

    let identity = adapter.identity().unwrap();
    assert_eq!(identity.worker_path, fixture.worker);
    assert_eq!(identity.worker_byte_length, fixture.worker.metadata().unwrap().len());
    assert_eq!(adapter.command().unwrap().get_program(), fixture.worker.as_os_str());
    assert_eq!(
        adapter.command().unwrap().get_current_dir(),
        Some(fixture.workspace_root.as_path())
    );

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.command().unwrap_err().contains("closed"));
}

#[test]
fn fixture_detects_mutated_worker_executable() {
    let fixture = TestRoot::new();
    let decision = capability_decision();
    let mut resources = ScenarioAdapterResources::default();

    let adapter = NativeWorkerFixture::install_with_executable(
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        fixture.worker.clone(),
        &mut resources,
    )
    .unwrap();

    fs::write(&fixture.worker, b"tampered worker executable").unwrap();
    assert!(adapter.command().unwrap_err().contains("changed"));
    let close = resources.close_all();
    assert_eq!(close.failures.len(), 1);
}
