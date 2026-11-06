use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::executable_artifact::lock_test_environment;
use crate::{
    CapabilityPreflightOutcome, CapabilityProbeFacts, GherkinScenarioId,
    ProcessContainmentGuarantee, ScenarioExecutionId, contract::runner_capability,
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TestRoot {
    root: PathBuf,
    driver: PathBuf,
    import_worker: PathBuf,
    scenario_root: PathBuf,
    workspace_root: PathBuf,
}

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-editor-ui-adapter-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let source_root = root.join("source");
        let scenario_root = root.join("scenario");
        let workspace_root = scenario_root.join("project");
        fs::create_dir_all(&source_root).unwrap();
        fs::create_dir_all(&workspace_root).unwrap();
        let driver = write_executable(
            &source_root.join(ExecutableRole::EditorUiDriver.file_name()),
            b"reviewed editor UI driver",
        );
        let import_worker = write_executable(
            &source_root.join(ExecutableRole::ImportWorker.file_name()),
            b"reviewed editor import worker",
        );
        Self {
            root: root.canonicalize().unwrap(),
            driver,
            import_worker,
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

fn write_executable(path: &Path, bytes: &[u8]) -> PathBuf {
    fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = path.metadata().unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }
    path.canonicalize().unwrap()
}

struct EnvironmentGuard {
    entries: Vec<(&'static str, Option<OsString>)>,
}

impl EnvironmentGuard {
    fn install(driver: &Path, import_worker: &Path) -> Self {
        let values = [
            (ExecutableRole::EditorUiDriver, driver),
            (ExecutableRole::ImportWorker, import_worker),
        ];
        let entries = values
            .into_iter()
            .map(|(role, path)| {
                let name = role.environment_variable();
                let previous = std::env::var_os(name);
                // FIXME: Audit that the environment access only happens in single-threaded code.
                unsafe { std::env::set_var(name, path) };
                (name, previous)
            })
            .collect();
        Self { entries }
    }
}

impl Drop for EnvironmentGuard {
    fn drop(&mut self) {
        for (name, previous) in self.entries.iter().rev() {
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

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("editor-ui-adapter-test-001").unwrap(),
    );
    let operating_system = "macos".to_owned();
    let architecture = "aarch64".to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "editor-ui-unix-host",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "editor-ui-containment",
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
    CapabilityExecutionDecision::for_test(
        execution_id,
        vec![
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::UnixEditorHost),
                probe: unix_host,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            },
        ],
    )
}

#[test]
fn adapter_hosts_and_revalidates_the_exact_editor_driver_stack() {
    let _environment_lock = lock_test_environment();
    let fixture = TestRoot::new();
    let _environment = EnvironmentGuard::install(&fixture.driver, &fixture.import_worker);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = EditorUiAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &capability_decision(),
        &mut resources,
    )
    .unwrap();

    let installation = adapter.installation();
    assert_eq!(installation.adapter(), ScenarioAdapter::EditorUi);
    assert_eq!(installation.filesystem_root(), fixture.workspace_root);
    assert_eq!(installation.clock(), InstalledClockControl::None);
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);

    let command = adapter.hierarchy_command().unwrap();
    assert_eq!(
        command.get_program(),
        fixture
            .scenario_root
            .join(ExecutableRole::EditorUiDriver.file_name())
    );
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [std::ffi::OsStr::new(HIERARCHY_DRIVER_ARGUMENT)]
    );
    assert_eq!(
        command.get_envs().find_map(|(name, value)| {
            (name == ExecutableRole::ImportWorker.environment_variable())
                .then(|| value.map(PathBuf::from))
                .flatten()
        }),
        Some(
            fixture
                .scenario_root
                .join(ExecutableRole::ImportWorker.file_name())
        )
    );
    adapter.validate_executables().unwrap();

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.hierarchy_command().unwrap_err().contains("closed"));
}
