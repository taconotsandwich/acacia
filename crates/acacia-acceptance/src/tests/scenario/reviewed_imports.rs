use super::*;
use crate::{
    AcceptanceEnvironment, AcceptanceWorld, CapabilityPreflightOutcome, CapabilityProbeFacts, CapabilityProbeLease,
    ProcessContainmentGuarantee, ReviewedImportAssertion, ScenarioCaseId, ScenarioCaseMetadata,
    host_probe::runner_capability,
};

#[test]
fn reviewed_supported_import_driver_projects_the_exact_hand_authored_scene() {
    let mut world = reviewed_import_world("import-supported-gltf-001", None);
    world.prepare_reviewed_supported_import().unwrap();
    world.execute_reviewed_supported_import().unwrap();
    world
        .record_reviewed_import(ReviewedImportAssertion::SupportedDependencies)
        .unwrap();
    world
        .record_reviewed_import(ReviewedImportAssertion::SupportedScene)
        .unwrap();
    world
        .record_reviewed_import(ReviewedImportAssertion::SupportedRegistry)
        .unwrap();
    assert!(world.scope.complete().unwrap().is_success());
}

#[test]
fn reviewed_rejected_import_driver_executes_all_outline_rows() {
    for (case, input, phase, kind, context) in [
        (
            "unsupported-extension",
            "unsupported file extension",
            "Preparation",
            "InvalidInput",
            "no source key, asset ID, or importer identity",
        ),
        (
            "malformed-gltf",
            "malformed glTF",
            "Analysis",
            "ImporterRejected",
            "malformed source key, asset ID, and gltf importer",
        ),
        (
            "missing-dependency",
            "glTF with one missing buffer",
            "Analysis",
            "ImporterRejected",
            "source key, asset ID, and gltf importer",
        ),
    ] {
        let mut world = reviewed_import_world("import-rejected-input-001", Some(case));
        world.prepare_reviewed_rejected_import(input).unwrap();
        world.execute_reviewed_rejected_import().unwrap();
        world.record_reviewed_rejected_failure(phase, kind).unwrap();
        world.record_reviewed_rejected_context(context).unwrap();
        world
            .record_reviewed_import(ReviewedImportAssertion::RejectedPublication)
            .unwrap();
        assert!(world.scope.complete().unwrap().is_success());
    }
}

#[test]
fn reviewed_changed_terrain_driver_records_semantic_republication() {
    let mut world = reviewed_import_world("import-settings-reimport-001", None);
    world.prepare_reviewed_changed_terrain().unwrap();
    world.execute_reviewed_changed_terrain().unwrap();
    for assertion in [
        ReviewedImportAssertion::ChangedTerrainIdentity,
        ReviewedImportAssertion::ChangedTerrainSetting,
        ReviewedImportAssertion::ChangedTerrainDigests,
        ReviewedImportAssertion::ChangedTerrainStaleSet,
    ] {
        world.record_reviewed_import(assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());
}

#[test]
fn reviewed_noop_terrain_driver_records_exact_publication_identity() {
    let mut world = reviewed_import_world("import-noop-reimport-001", None);
    world.prepare_reviewed_noop_terrain().unwrap();
    world.execute_reviewed_noop_terrain().unwrap();
    for assertion in [
        ReviewedImportAssertion::NoopResult,
        ReviewedImportAssertion::NoopGeneration,
        ReviewedImportAssertion::NoopChangedAssets,
        ReviewedImportAssertion::NoopArtifacts,
        ReviewedImportAssertion::NoopStaleSet,
    ] {
        world.record_reviewed_import(assertion).unwrap();
    }
    assert!(world.scope.complete().unwrap().is_success());
}

fn reviewed_import_world(scenario_id: &str, case_id: Option<&str>) -> AcceptanceWorld {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::ImportProcess]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = ScenarioId::parse(scenario_id).unwrap();
    metadata.environment = AcceptanceEnvironment::Editor;
    metadata.capabilities = BTreeSet::from([
        ScenarioCapability::UnixEditorHost,
        ScenarioCapability::CompleteDescendantContainment,
    ]);
    metadata.cases = if scenario_id == "import-rejected-input-001" {
        ["unsupported-extension", "malformed-gltf", "missing-dependency"]
            .into_iter()
            .enumerate()
            .map(|(index, case)| ScenarioCaseMetadata::new(ScenarioCaseId::parse(case).unwrap(), index + 1).unwrap())
            .collect()
    } else {
        Vec::new()
    };
    let scenario_id = metadata.scenario_id.clone();
    let execution_id = match case_id {
        Some(case_id) => ScenarioExecutionId::outline(scenario_id, ScenarioCaseId::parse(case_id).unwrap()),
        None => ScenarioExecutionId::ordinary(scenario_id),
    };
    let fixture = crate::identify_fixture_directory_source(
        "c9_import_workflows",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let operating_system = std::env::consts::OS.to_owned();
    let architecture = std::env::consts::ARCH.to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "reviewed-import-unix-host",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let containment =
        CapabilityProbeLease::complete_descendant_containment_for_test("reviewed-import-containment", || {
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
