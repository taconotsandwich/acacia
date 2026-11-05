use std::{
    ffi::OsString,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::executable_artifact::lock_test_environment;
use crate::{
    CapabilityPreflightOutcome, GherkinScenarioId, ProcessContainmentGuarantee,
    ScenarioExecutionId, contract::runner_capability,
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
        let worker = source_root.join(ExecutableRole::AcceptanceTest.file_name());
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

struct EnvironmentGuard {
    worker: Option<OsString>,
}

impl EnvironmentGuard {
    fn install(worker: &Path) -> Self {
        let worker_name = ExecutableRole::AcceptanceTest.environment_variable();
        let previous = Self {
            worker: std::env::var_os(worker_name),
        };
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(worker_name, worker) };
        previous
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        restore_environment(
            ExecutableRole::AcceptanceTest.environment_variable(),
            self.worker.as_ref(),
        );
    }
}

fn restore_environment(name: &str, value: Option<&OsString>) {
    if let Some(value) = value {
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(name, value) };
    } else {
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::remove_var(name) };
    }
}

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("native-worker-fixture-test-001").unwrap(),
    );
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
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
fn fixture_hosts_and_revalidates_exact_worker_artifact() {
    let _environment_lock = lock_test_environment();
    let fixture = TestRoot::new();
    let _environment = EnvironmentGuard::install(&fixture.worker);
    let decision = capability_decision();
    let mut resources = ScenarioAdapterResources::default();

    let adapter = NativeWorkerFixture::install(
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
    )
    .unwrap();

    let identity = adapter.identity().unwrap();
    assert_eq!(identity.worker_source_path, fixture.worker);
    assert!(
        identity
            .worker_hosted_path
            .starts_with(&fixture.scenario_root)
    );
    assert_eq!(
        identity.worker_byte_length,
        fixture.worker.metadata().unwrap().len()
    );
    assert_eq!(
        adapter.command().unwrap().get_current_dir(),
        Some(fixture.workspace_root.as_path())
    );

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.command().unwrap_err().contains("closed"));
}
