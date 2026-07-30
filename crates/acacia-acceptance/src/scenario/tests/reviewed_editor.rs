use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
    sync::{LazyLock, Mutex},
};

use super::*;
use crate::{
    contract::runner_capability, AcceptanceEnvironment, AcceptanceWorld,
    CapabilityPreflightOutcome, CapabilityProbeFacts, CapabilityProbeLease,
    ProcessContainmentGuarantee, ReviewedEditorAssertion, ScenarioCaseId, ScenarioCaseMetadata,
};

type Drafts = Rc<RefCell<Vec<ScenarioCompletionDraft>>>;

static ENVIRONMENT_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

#[test]
fn reviewed_authoring_outline_executes_all_five_independent_actions() {
    let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
    for (ordinal, case_id, action, projection) in [
        (
            1,
            "create-top-level-node",
            "create Gameplay Root as a top-level 3D node",
            "created Gameplay Root",
        ),
        (2, "select-camera", "select Camera", "selected Camera"),
        (
            3,
            "rename-camera",
            "rename Camera to Gameplay Camera",
            "renamed Gameplay Camera",
        ),
        (4, "disable-camera", "disable Camera", "disabled Camera"),
        (
            5,
            "enable-disabled-root",
            "enable the authored disabled root",
            "enabled authored root",
        ),
    ] {
        let (mut world, drafts) = reviewed_editor_world(
            "editor-authoring-action-001",
            Some((case_id, ordinal)),
            false,
        );
        world.prepare_reviewed_editor_authoring().unwrap();
        world.execute_reviewed_editor_action(action).unwrap();
        world
            .record_reviewed_editor_action_projection(projection)
            .unwrap();
        assert!(world.scope.complete().unwrap().is_success());
        assert_text(
            &observations(&drafts),
            "authoring.case-map",
            "create-top-level-node=>Gameplay Root top-level 3D node, selection, dirty, history projection; select-camera=>selected Camera projection; rename-camera=>Gameplay Camera projection; disable-camera=>disabled Camera projection; enable-disabled-root=>enabled authored root projection",
        );
    }
}

#[test]
fn reviewed_history_and_save_reopen_execute_through_the_owned_session() {
    let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
    let (mut history, history_drafts) =
        reviewed_editor_world("editor-history-undo-redo-001", None, false);
    history.prepare_reviewed_editor_history().unwrap();
    history.execute_reviewed_editor_history().unwrap();
    history
        .record_reviewed_editor(ReviewedEditorAssertion::HistoryTrace)
        .unwrap();
    history
        .record_reviewed_editor(ReviewedEditorAssertion::HistoryIdentity)
        .unwrap();
    assert!(history.scope.complete().unwrap().is_success());
    let history_observations = observations(&history_drafts);
    assert_text(
        &history_observations,
        "history.transition-trace",
        "renamed projection, exact initial projection after undo, exact renamed projection after redo",
    );
    assert_text(
        &history_observations,
        "history.transaction-identity",
        "undo and redo report the same nonempty transaction ID",
    );

    let (mut save, save_drafts) = reviewed_editor_world("editor-save-reopen-001", None, false);
    save.prepare_reviewed_editor_save().unwrap();
    save.execute_reviewed_editor_save().unwrap();
    for assertion in [
        ReviewedEditorAssertion::SavedBytes,
        ReviewedEditorAssertion::ReopenedProjection,
        ReviewedEditorAssertion::ReopenedClean,
    ] {
        save.record_reviewed_editor(assertion).unwrap();
    }
    assert!(save.scope.complete().unwrap().is_success());
    let save_observations = observations(&save_drafts);
    assert_text(
        &save_observations,
        "saved-world.bytes",
        "byte-identical to independently reviewed canonical Main Camera world bytes",
    );
    assert_text(
        &save_observations,
        "reopened.semantic-projection",
        "exact reviewed Main Camera projection",
    );
    assert_text(&save_observations, "reopened.dirty-state", "clear");
}

#[test]
fn reviewed_process_routes_execute_parity_and_malformed_rollback() {
    let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
    let (mut parity, parity_drafts) = reviewed_editor_world("editor-ndjson-parity-001", None, true);
    parity.prepare_reviewed_editor_parity().unwrap();
    parity.prepare_reviewed_editor_request_sequence().unwrap();
    parity.execute_reviewed_editor_parity().unwrap();
    for assertion in [
        ReviewedEditorAssertion::RouteResponses,
        ReviewedEditorAssertion::RouteProjections,
        ReviewedEditorAssertion::RouteParity,
    ] {
        parity.record_reviewed_editor(assertion).unwrap();
    }
    assert!(parity.scope.complete().unwrap().is_success());
    let parity_observations = observations(&parity_drafts);
    assert_text(
        &parity_observations,
        "direct.response-sequence",
        "exact reviewed select Camera, rename Main Camera, enable disabled root responses",
    );
    assert_text(
        &parity_observations,
        "ndjson.response-sequence",
        "exact reviewed select Camera, rename Main Camera, enable disabled root responses",
    );
    assert_text(
        &parity_observations,
        "direct.final-projection",
        "exact reviewed edited project projection",
    );
    assert_text(
        &parity_observations,
        "ndjson.final-projection",
        "exact reviewed edited project projection",
    );
    assert_text(
        &parity_observations,
        "route-parity",
        "direct and NDJSON response sequences and final projections are identical",
    );

    let (mut malformed, malformed_drafts) =
        reviewed_editor_world("editor-malformed-route-rollback-001", None, true);
    malformed.prepare_reviewed_editor_rollback().unwrap();
    malformed
        .execute_reviewed_editor_malformed_request()
        .unwrap();
    malformed
        .record_reviewed_editor(ReviewedEditorAssertion::MalformedResponse)
        .unwrap();
    malformed
        .record_reviewed_editor(ReviewedEditorAssertion::MalformedUnchanged)
        .unwrap();
    assert!(malformed.scope.complete().unwrap().is_success());
    let malformed_observations = observations(&malformed_drafts);
    assert_text(
        &malformed_observations,
        "route.response",
        "InvalidArguments naming the missing name argument",
    );
    assert_text(
        &malformed_observations,
        "editor.projection-digests",
        "world, selection, undo, redo, dirty-state, and disk projections equal their recorded pre-request values",
    );
}

fn reviewed_editor_world(
    scenario_id: &str,
    case: Option<(&str, usize)>,
    contained: bool,
) -> (AcceptanceWorld, Drafts) {
    let adapters = if contained {
        BTreeSet::from([
            ScenarioAdapter::EditorSession,
            ScenarioAdapter::EditorNdjsonProcess,
        ])
    } else {
        BTreeSet::from([ScenarioAdapter::EditorSession])
    };
    let mut metadata = metadata_with(adapters, ClockControl::None, RandomnessControl::None);
    metadata.scenario_id = GherkinScenarioId::parse(scenario_id).unwrap();
    metadata.environment = AcceptanceEnvironment::Editor;
    metadata.capabilities = if contained {
        BTreeSet::from([
            ScenarioCapability::UnixEditorHost,
            ScenarioCapability::CompleteDescendantContainment,
        ])
    } else {
        BTreeSet::from([ScenarioCapability::UnixEditorHost])
    };
    let execution_id = match case {
        Some((case_id, ordinal)) => {
            let case_id = ScenarioCaseId::parse(case_id).unwrap();
            metadata.cases =
                vec![ScenarioCaseMetadata::reviewed(case_id.clone(), ordinal).unwrap()];
            ScenarioExecutionId::outline(metadata.scenario_id.clone(), case_id)
        }
        None => ScenarioExecutionId::ordinary(metadata.scenario_id.clone()),
    };
    let authority = test_evidence_authority(execution_id.clone(), metadata.clone());
    let fixture = crate::identify_fixture_source(
        "editor_authoring",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let operating_system = std::env::consts::OS.to_owned();
    let architecture = std::env::consts::ARCH.to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "reviewed-editor-unix-host",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let mut outcomes = vec![CapabilityPreflightOutcome::Available {
        requirement: runner_capability(ScenarioCapability::UnixEditorHost),
        probe: unix_host,
    }];
    if contained {
        outcomes.push(CapabilityPreflightOutcome::Available {
            requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
            probe: CapabilityProbeLease::complete_descendant_containment_for_test(
                "reviewed-editor-containment",
                || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
            ),
        });
    }
    let decision = CapabilityExecutionDecision::for_test(execution_id.clone(), outcomes);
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
