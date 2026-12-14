use std::{collections::BTreeSet, path::Path};

use super::*;
use crate::{
    AcceptanceEnvironment, AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeFacts, CapabilityProbeLease,
    ProcessContainmentGuarantee, ReviewedHierarchyAssertion, host_probe::runner_capability,
};

#[test]
fn reviewed_multiple_root_hierarchy_executes_the_real_editor_callback() {
    let mut world = reviewed_hierarchy_world("editor-hierarchy-multiple-roots-001");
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
}

#[test]
fn reviewed_mixed_dimension_hierarchy_records_typed_atomic_rejection() {
    let mut world = reviewed_hierarchy_world("editor-hierarchy-invalid-dimension-001");
    world.prepare_reviewed_invalid_dimension_hierarchy().unwrap();
    world.execute_reviewed_invalid_dimension_hierarchy().unwrap();
    for assertion in [
        ReviewedHierarchyAssertion::DimensionError,
        ReviewedHierarchyAssertion::RejectedState,
        ReviewedHierarchyAssertion::PublicDiagnostic,
    ] {
        world.record_reviewed_hierarchy(assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());
}

fn reviewed_hierarchy_world(scenario_id: &str) -> AcceptanceWorld {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::EditorUi]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = ScenarioId::parse(scenario_id).unwrap();
    metadata.environment = AcceptanceEnvironment::Editor;
    metadata.capabilities = BTreeSet::from([
        ScenarioCapability::UnixEditorHost,
        ScenarioCapability::CompleteDescendantContainment,
    ]);
    let execution_id = ScenarioExecutionId::ordinary(metadata.scenario_id.clone());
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
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("reviewed-hierarchy-containment", || {
            Some(ProcessContainmentGuarantee::CompleteDescendantTree)
        });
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
    let plan = ScenarioPlan::new(execution_id, metadata, Some(fixture), decision).unwrap();
    crate::initialize_editor_registry();
    let mut world = AcceptanceWorld::default();
    world.scope.install(plan).unwrap();
    world
}
