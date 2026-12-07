use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::executable_artifact::ExecutableLocations;
use crate::{
    CapabilityPreflightOutcome, CapabilityProbeFacts, GherkinScenarioId, ScenarioExecutionId,
    contract::runner_capability,
};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TestRoot {
    root: PathBuf,
    source: PathBuf,
    scenario_root: PathBuf,
    workspace_root: PathBuf,
}

impl TestRoot {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-import-process-adapter-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let source_root = root.join("source");
        let scenario_root = root.join("scenario");
        let workspace_root = scenario_root.join("project");
        fs::create_dir_all(&source_root).unwrap();
        fs::create_dir_all(&workspace_root).unwrap();
        let source = source_root.join(ExecutableRole::ImportWorker.file_name());
        fs::write(&source, b"reviewed import worker executable").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let mut permissions = source.metadata().unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&source, permissions).unwrap();
        }
        Self {
            root: root.canonicalize().unwrap(),
            source: source.canonicalize().unwrap(),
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

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id =
        ScenarioExecutionId::ordinary(GherkinScenarioId::parse("import-process-adapter-test-001").unwrap());
    let operating_system = "macos".to_owned();
    let architecture = "aarch64".to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "unix-editor",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
        Some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
    });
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
fn adapter_hosts_and_revalidates_the_exact_import_worker() {
    let fixture = TestRoot::new();
    let mut resources = ScenarioAdapterResources::with_executables(
        ExecutableLocations::default().with(ExecutableRole::ImportWorker, &fixture.source),
    );
    let adapter = ImportProcessAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        &capability_decision(),
        &mut resources,
    )
    .unwrap();

    let installation = adapter.installation();
    assert_eq!(installation.adapter(), ScenarioAdapter::ImportProcess);
    assert_eq!(installation.filesystem_root(), fixture.workspace_root);
    assert_eq!(installation.clock(), InstalledClockControl::None);
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);
    assert_eq!(
        adapter.worker_path().unwrap(),
        acacia_paths::install::Bundle::prefix(fixture.scenario_root.clone())
            .tool(acacia_paths::install::Tool::ImportWorker)
    );

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.worker_path().unwrap_err().contains("closed"));
}
