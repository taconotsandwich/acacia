use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
};

use super::*;
use crate::{
    AcceptanceEnvironment, AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeFacts,
    CapabilityProbeLease, ProcessContainmentGuarantee, ReviewedHierarchyAssertion,
    contract::runner_capability, executable_artifact::lock_test_environment,
};

type Drafts = Rc<RefCell<Vec<ScenarioCompletionDraft>>>;

#[test]
fn reviewed_multiple_root_hierarchy_executes_the_real_editor_callback() {
    let _environment_lock = lock_test_environment();
    let (mut world, drafts) = reviewed_hierarchy_world("editor-hierarchy-multiple-roots-001");
    world.prepare_reviewed_multiple_root_hierarchy().unwrap();
    world.execute_reviewed_multiple_root_hierarchy().unwrap();
    for assertion in [
        ReviewedHierarchyAssertion::OrderedRoots,
        ReviewedHierarchyAssertion::WorldSubtree,
        ReviewedHierarchyAssertion::CameraSelection,
    ] {
        world.record_reviewed_hierarchy(assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());

    let observations = observations(&drafts);
    assert_eq!(observations.len(), 4);
    assert_eq!(
        observations.get("hierarchy.root-count"),
        Some(&ObservationValue::U64(2))
    );
    assert_text(&observations, "hierarchy.root-order", "Camera, World");
    assert_text(
        &observations,
        "world.subtree-digest",
        "equals the recorded original World subtree digest",
    );
    assert_text(&observations, "selection.node-name", "Camera");
}

#[test]
fn reviewed_mixed_dimension_hierarchy_records_typed_atomic_rejection() {
    let _environment_lock = lock_test_environment();
    let (mut world, drafts) = reviewed_hierarchy_world("editor-hierarchy-invalid-dimension-001");
    world
        .prepare_reviewed_invalid_dimension_hierarchy()
        .unwrap();
    world
        .execute_reviewed_invalid_dimension_hierarchy()
        .unwrap();
    for assertion in [
        ReviewedHierarchyAssertion::DimensionError,
        ReviewedHierarchyAssertion::RejectedState,
        ReviewedHierarchyAssertion::PublicDiagnostic,
    ] {
        world.record_reviewed_hierarchy(assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());

    let observations = observations(&drafts);
    assert_eq!(observations.len(), 3);
    assert_text(
        &observations,
        "drop.error-class",
        "typed dimension-validation error",
    );
    assert_text(
        &observations,
        "editor-state.projection-digest",
        "hierarchy, selection, undo, redo, and world equal their recorded pre-drop projection",
    );
    assert_text(
        &observations,
        "ui.diagnostic",
        "exact reviewed public mixed-dimension diagnostic",
    );
}

fn reviewed_hierarchy_world(scenario_id: &str) -> (AcceptanceWorld, Drafts) {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::EditorUi]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse(scenario_id).unwrap();
    metadata.environment = AcceptanceEnvironment::Editor;
    metadata.capabilities = BTreeSet::from([
        ScenarioCapability::UnixEditorHost,
        ScenarioCapability::CompleteDescendantContainment,
    ]);
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
    let authority = test_evidence_authority(execution_id.clone(), metadata.clone());
    let fixture = crate::identify_fixture_directory_source(
        "c9_hierarchy_ui",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let operating_system = std::env::consts::OS.to_owned();
    let architecture = std::env::consts::ARCH.to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "reviewed-hierarchy-unix-host",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "reviewed-hierarchy-containment",
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
    let decision = CapabilityExecutionDecision::for_test(
        execution_id.clone(),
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
    );
    let drafts = Rc::new(RefCell::new(Vec::new()));
    let sink_drafts = Rc::clone(&drafts);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, _| {
        sink_drafts.borrow_mut().push(draft);
        Ok(())
    });
    let plan = ScenarioPlan::new(
        execution_id,
        metadata,
        authority,
        Some(fixture),
        decision,
        sink,
    )
    .unwrap();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    (world, drafts)
}

fn observations(drafts: &Drafts) -> BTreeMap<String, ObservationValue> {
    let drafts = drafts.borrow();
    assert_eq!(drafts.len(), 1);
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

fn assert_text(observations: &BTreeMap<String, ObservationValue>, id: &str, expected: &str) {
    assert_eq!(
        observations.get(id),
        Some(&ObservationValue::Text(expected.to_owned()))
    );
}
