use std::{
    cell::Cell,
    ffi::OsString,
    fs,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::executable_artifact::lock_test_environment;
use crate::{
    CapabilityPreflightOutcome, GherkinScenarioId, ProcessContainmentGuarantee, ScenarioCapability,
    ScenarioExecutionId, contract::runner_capability,
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TestRoot {
    root: PathBuf,
    executable: PathBuf,
    import_worker: PathBuf,
    scenario_root: PathBuf,
    workspace_root: PathBuf,
}

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-cli-process-adapter-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let source_root = root.join("source");
        let scenario_root = root.join("scenario");
        let workspace_root = scenario_root.join("project");
        fs::create_dir_all(&source_root).unwrap();
        fs::create_dir_all(&workspace_root).unwrap();
        let executable = source_root.join(format!("acacia{}", std::env::consts::EXE_SUFFIX));
        fs::write(&executable, b"reviewed Acacia CLI executable").unwrap();
        let import_worker = source_root.join(format!(
            "acacia-import-worker{}",
            std::env::consts::EXE_SUFFIX
        ));
        fs::write(&import_worker, b"reviewed Acacia import worker executable").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            for path in [&executable, &import_worker] {
                let mut permissions = path.metadata().unwrap().permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(path, permissions).unwrap();
            }
        }
        Self {
            root: root.canonicalize().unwrap(),
            executable: executable.canonicalize().unwrap(),
            import_worker: import_worker.canonicalize().unwrap(),
            scenario_root: scenario_root.canonicalize().unwrap(),
            workspace_root: workspace_root.canonicalize().unwrap(),
        }
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

struct EnvironmentGuard {
    previous_cli: Option<OsString>,
    previous_import_worker: Option<OsString>,
}

impl EnvironmentGuard {
    fn install(executable: &Path, import_worker: &Path) -> Self {
        let cli_name = ExecutableRole::AcaciaCli.environment_variable();
        let import_worker_name = ExecutableRole::ImportWorker.environment_variable();
        let previous_cli = std::env::var_os(cli_name);
        let previous_import_worker = std::env::var_os(import_worker_name);
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(cli_name, executable) };
        // FIXME: Audit that the environment access only happens in single-threaded code.
        unsafe { std::env::set_var(import_worker_name, import_worker) };
        Self {
            previous_cli,
            previous_import_worker,
        }
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        let cli_name = ExecutableRole::AcaciaCli.environment_variable();
        if let Some(previous) = &self.previous_cli {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::set_var(cli_name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::remove_var(cli_name) };
        }
        let import_worker_name = ExecutableRole::ImportWorker.environment_variable();
        if let Some(previous) = &self.previous_import_worker {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::set_var(import_worker_name, previous) };
        } else {
            // FIXME: Audit that the environment access only happens in single-threaded code.
            unsafe { std::env::remove_var(import_worker_name) };
        }
    }
}

fn capability_free_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("cli-process-adapter-test-001").unwrap(),
    );
    CapabilityExecutionDecision::for_test(execution_id, Vec::new())
}

fn contained_decision(
    observed: Rc<Cell<Option<ProcessContainmentGuarantee>>>,
) -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("cli-process-contained-test-001").unwrap(),
    );
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("containment", move || {
            observed.get()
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
fn adapter_hosts_and_revalidates_the_exact_cli_inside_scenario_ownership() {
    let _environment_lock = lock_test_environment();
    let fixture = TestRoot::new();
    let _environment = EnvironmentGuard::install(&fixture.executable, &fixture.import_worker);
    let decision = capability_free_decision();
    let mut resources = ScenarioAdapterResources::default();

    let adapter = CliProcessAdapter::install_with_outer_owner(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &decision,
        &mut resources,
        RetainedOuterProcessOwner::for_test(RESOURCE_NAME),
    )
    .unwrap();

    let installation = adapter.installation();
    assert_eq!(installation.adapter(), ScenarioAdapter::CliProcess);
    assert_eq!(installation.filesystem_root(), fixture.workspace_root);
    assert_eq!(installation.clock(), InstalledClockControl::None);
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);
    let command = adapter.command().unwrap();
    assert_eq!(
        command.get_current_dir(),
        Some(fixture.workspace_root.as_path())
    );
    assert_eq!(
        command.get_program(),
        fixture
            .scenario_root
            .join(format!("acacia{}", std::env::consts::EXE_SUFFIX))
    );
    assert!(command.get_envs().any(|(name, value)| {
        name == ExecutableRole::ImportWorker.environment_variable()
            && value
                == Some(
                    fixture
                        .scenario_root
                        .join(format!(
                            "acacia-import-worker{}",
                            std::env::consts::EXE_SUFFIX
                        ))
                        .as_os_str(),
                )
    }));
    adapter.validate_executable().unwrap();

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.command().unwrap_err().contains("closed"));

    let contained_fixture = TestRoot::new();
    let _contained_environment = EnvironmentGuard::install(
        &contained_fixture.executable,
        &contained_fixture.import_worker,
    );
    let observed = Rc::new(Cell::new(Some(
        ProcessContainmentGuarantee::CompleteDescendantTree,
    )));
    let decision = contained_decision(Rc::clone(&observed));
    let mut contained_resources = ScenarioAdapterResources::default();
    let contained = CliProcessAdapter::install_with_outer_owner(
        ClockControl::None,
        RandomnessControl::None,
        &contained_fixture.workspace_root,
        &contained_fixture.scenario_root,
        &decision,
        &mut contained_resources,
        RetainedOuterProcessOwner::for_test(RESOURCE_NAME),
    )
    .unwrap();
    contained.validate_executable().unwrap();
    observed.set(None);
    assert!(
        contained
            .validate_executable()
            .unwrap_err()
            .contains("guarantee drifted")
    );
    observed.set(Some(ProcessContainmentGuarantee::CompleteDescendantTree));
    let close = contained_resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
}
