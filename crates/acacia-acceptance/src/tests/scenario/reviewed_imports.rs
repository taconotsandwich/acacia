use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use super::*;
use crate::{
    contract::runner_capability, AcceptanceEnvironment, AcceptanceWorld,
    CapabilityPreflightOutcome, CapabilityProbeFacts, CapabilityProbeLease,
    ProcessContainmentGuarantee, ReviewedImportAssertion, ScenarioCaseId, ScenarioCaseMetadata,
};

type Drafts = Rc<RefCell<Vec<ScenarioCompletionDraft>>>;

#[test]
fn reviewed_supported_import_driver_preserves_the_public_mesh_decode_failure() {
    let (mut world, drafts) = reviewed_import_world("import-supported-gltf-001", None);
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

    let observations = observations(&drafts);
    assert_eq!(observations.len(), 5);
    assert_text(
        &observations,
        "dependencies.source-paths-digests",
        "exact hand-authored source dependency path and digest projection",
    );
    assert_text(
        &observations,
        "dependencies.staged-paths-digests",
        "exact hand-authored staged dependency path and digest projection",
    );
    let Some(ObservationValue::Text(scene)) = observations.get("scene.projection") else {
        panic!("supported import scene projection must be textual");
    };
    assert!(
        scene.contains("decode reviewed mesh") && scene.contains("truncated index data"),
        "{scene}"
    );
    assert_ne!(
        scene,
        "exact hand-authored hierarchy, mesh fields, material binding, and texture key"
    );
    assert_text(
        &observations,
        "registry.dependency-graph",
        "exact hand-authored registry dependency graph",
    );
    assert_text(
        &observations,
        "objects.digests",
        "every published object digest equals the hand-authored projection",
    );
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
        let (mut world, drafts) = reviewed_import_world("import-rejected-input-001", Some(case));
        world.prepare_reviewed_rejected_import(input).unwrap();
        world.execute_reviewed_rejected_import().unwrap();
        world.record_reviewed_rejected_failure(phase, kind).unwrap();
        world.record_reviewed_rejected_context(context).unwrap();
        world
            .record_reviewed_import(ReviewedImportAssertion::RejectedPublication)
            .unwrap();
        assert!(world.scope.complete().unwrap().is_success());

        let observations = observations(&drafts);
        assert_eq!(observations.len(), 8);
        assert_text(
            &observations,
            "failure.case-map",
            "unsupported-extension=>Preparation/InvalidInput; \
             malformed-gltf=>Analysis/ImporterRejected; \
             missing-dependency=>Analysis/ImporterRejected",
        );
        assert_text(
            &observations,
            "source-context.case-map",
            "unsupported-extension=>no source key, asset ID, importer; \
             malformed-gltf=>malformed source key, asset ID, gltf importer; \
             missing-dependency=>source key, asset ID, gltf importer",
        );
        for id in [
            "publication.registry-count",
            "publication.manifest-count",
            "publication.object-count",
            "publication.imported-source-count",
            "publication.dependency-count",
            "publication.staging-count",
        ] {
            assert_eq!(observations.get(id), Some(&ObservationValue::U64(0)));
        }
    }
}

#[test]
fn reviewed_changed_terrain_driver_records_semantic_republication() {
    let (mut world, drafts) = reviewed_import_world("import-settings-reimport-001", None);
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

    let observations = observations(&drafts);
    assert_eq!(observations.len(), 5);
    assert_text(
        &observations,
        "source-asset.id",
        "equals the recorded pre-reimport source asset ID",
    );
    assert_eq!(
        observations.get("terrain.tile-world-size"),
        Some(&ObservationValue::U64(8))
    );
    assert_text(
        &observations,
        "action.digest",
        "differs from the recorded tile_world_size=1 action digest",
    );
    assert_text(
        &observations,
        "object.digest",
        "differs from the recorded tile_world_size=1 object digest",
    );
    assert_eq!(
        observations.get("stale-asset.count"),
        Some(&ObservationValue::U64(0))
    );
}

#[test]
fn reviewed_noop_terrain_driver_records_exact_publication_identity() {
    let (mut world, drafts) = reviewed_import_world("import-noop-reimport-001", None);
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

    let observations = observations(&drafts);
    assert_eq!(observations.len(), 6);
    assert_text(&observations, "import.result", "Skipped");
    assert_text(
        &observations,
        "generation.sha",
        "equals the recorded pre-reimport generation SHA",
    );
    assert_text(
        &observations,
        "project-import-head.bytes",
        "byte-identical to the recorded pre-reimport HEAD bytes",
    );
    assert_eq!(
        observations.get("changed-asset-id.count"),
        Some(&ObservationValue::U64(0))
    );
    assert_text(
        &observations,
        "artifact.projection",
        "every artifact identity, dependency, and object digest equals the recorded \
         pre-reimport projection",
    );
    assert_eq!(
        observations.get("stale-asset.count"),
        Some(&ObservationValue::U64(0))
    );
}

fn reviewed_import_world(scenario_id: &str, case_id: Option<&str>) -> (AcceptanceWorld, Drafts) {
    let mut metadata = metadata_with(
        BTreeSet::from([ScenarioAdapter::ImportProcess]),
        ClockControl::None,
        RandomnessControl::None,
    );
    metadata.scenario_id = GherkinScenarioId::parse(scenario_id).unwrap();
    metadata.environment = AcceptanceEnvironment::Editor;
    metadata.capabilities = BTreeSet::from([
        ScenarioCapability::UnixEditorHost,
        ScenarioCapability::CompleteDescendantContainment,
    ]);
    metadata.cases = if scenario_id == "import-rejected-input-001" {
        [
            "unsupported-extension",
            "malformed-gltf",
            "missing-dependency",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, case)| {
            ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse(case).unwrap(), index + 1).unwrap()
        })
        .collect()
    } else {
        Vec::new()
    };
    let scenario_id = metadata.scenario_id.clone();
    let execution_id = match case_id {
        Some(case_id) => {
            ScenarioExecutionId::outline(scenario_id, ScenarioCaseId::parse(case_id).unwrap())
        }
        None => ScenarioExecutionId::ordinary(scenario_id),
    };
    let authority = test_evidence_authority(execution_id.clone(), metadata.clone());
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
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "reviewed-import-containment",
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
