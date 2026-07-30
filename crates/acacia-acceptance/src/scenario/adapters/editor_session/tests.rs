use std::{
    path::Path,
    sync::{LazyLock, Mutex},
};

use super::*;
use crate::{
    contract::runner_capability, identify_fixture_directory_source, CapabilityPreflightOutcome,
    CapabilityProbeFacts, FixtureSourceKind, FixtureWorkspace, GherkinScenarioId,
    ProcessContainmentGuarantee, ScenarioExecutionId,
};

static ENVIRONMENT_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("editor-session-adapter-test-001").unwrap(),
    );
    let operating_system = std::env::consts::OS.to_owned();
    let architecture = std::env::consts::ARCH.to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "editor-session-unix-host",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "editor-session-containment",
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
fn adapter_owns_reopens_and_closes_one_exact_editor_session() {
    let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let identity = identify_fixture_directory_source(
        "editor_authoring",
        FixtureSourceKind::Local,
        &manifest_dir.join("tests/fixtures"),
        &manifest_dir.join("../../samples"),
    )
    .unwrap();
    let workspace = FixtureWorkspace::copy_from_identity(&identity).unwrap();
    let filesystem_root = workspace.working_root().to_owned();
    let scenario_root = workspace.scenario_root().to_owned();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = EditorSessionAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &filesystem_root,
        &scenario_root,
        &capability_decision(),
        &mut resources,
    )
    .unwrap();

    let installation = adapter.installation();
    assert_eq!(installation.adapter(), ScenarioAdapter::EditorSession);
    assert_eq!(installation.filesystem_root(), filesystem_root);
    assert_eq!(installation.clock(), InstalledClockControl::None);
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);
    assert_eq!(
        adapter.session().unwrap().project_path(),
        filesystem_root.display().to_string()
    );
    adapter.validate_import_worker().unwrap();
    adapter.reopen().unwrap();
    assert_eq!(
        adapter.session().unwrap().project_path(),
        filesystem_root.display().to_string()
    );

    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(adapter.session().unwrap_err().contains("closed"));
    workspace.remove().unwrap();
    assert!(!scenario_root.exists());
    identity.validate_current_source().unwrap();
}
