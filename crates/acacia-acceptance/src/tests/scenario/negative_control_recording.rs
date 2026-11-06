use std::{collections::BTreeSet, path::Path, rc::Rc};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, MutationId, MutationOutcome, MutationSource,
    NegativeControl, NegativeControlId, OracleId, RequirementId,
};

use super::*;
use crate::{
    ArtifactLogicalPath, ArtifactMediaType, ExpectedValueAuthority, ObservationContract,
    ObservationExpectation, ObservationId, ObservationRequirement, ObservationSetContract,
    ObservationUnit, ObservationValue, ObservationVerdict, ObservedObservation, ScenarioArtifact,
    ScenarioArtifactId, ScenarioArtifactSet, ScenarioReviewStatus,
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy, ScenarioNegativeControlBinding},
};

const OBSERVATION_ID: &str = "reference.position-y";
const EXPECTED_VALUE: i64 = 10;

fn control_metadata(scenario_id: &str) -> ScenarioMetadata {
    let mut metadata = metadata_with(BTreeSet::new(), ClockControl::None, RandomnessControl::None);
    metadata.source_path = PathBuf::from(format!("{scenario_id}.feature"));
    metadata.scenario = format!("Negative control {scenario_id}");
    metadata.scenario_id = GherkinScenarioId::parse(scenario_id).unwrap();
    metadata.requirement_id =
        RequirementId::parse(format!("runtime.acceptance.{scenario_id}")).unwrap();
    metadata
}

fn control_policy(
    scenario_id: &str,
    control_id: &NegativeControlId,
) -> (ScenarioEvidencePolicy, MutationId) {
    let oracle_id = OracleId::parse(format!("oracle.{scenario_id}")).unwrap();
    let mutation_id = MutationId::parse(format!("mutation.{scenario_id}")).unwrap();
    let observation_id = ObservationId::parse(OBSERVATION_ID).unwrap();
    let policy = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse(format!("acceptance.{scenario_id}")).unwrap(),
        oracle_id.clone(),
        vec![observation_id.clone()],
        ObservationSetContract::new(vec![
            ObservationContract::new(
                observation_id.clone(),
                ObservationRequirement::Required,
                ObservationUnit::WorldUnits,
                ObservationExpectation::Exact(ObservationValue::I64(EXPECTED_VALUE)),
                ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(
                    scenario_id.as_bytes(),
                )),
            )
            .unwrap(),
        ])
        .unwrap(),
        vec![ScenarioNegativeControlBinding::new(
            NegativeControl {
                id: control_id.clone(),
                oracle_id,
                mutation_id: mutation_id.clone(),
                mutation: "replace the reviewed reference result".to_owned(),
                expected_detection: "the bound observation changes verdict".to_owned(),
            },
            observation_id,
        )],
    )
    .unwrap();
    (policy, mutation_id)
}

fn control_scope(
    scenario_id: &str,
    control_name: &str,
) -> (
    ScenarioScope,
    CompletionRecords,
    NegativeControlId,
    MutationId,
) {
    let metadata = control_metadata(scenario_id);
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let control_id = NegativeControlId::parse(control_name).unwrap();
    let (policy, mutation_id) = control_policy(scenario_id, &control_id);
    let authority = ScenarioEvidenceAuthority::for_test(
        execution_id.clone(),
        metadata.clone(),
        policy,
        ScenarioReviewStatus::Approved,
    );
    let fixture = identify_fixture_source(
        "falling_body",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let decision = CapabilityExecutionDecision::for_test(execution_id.clone(), Vec::new());
    let recorded = Rc::new(RefCell::new(Vec::new()));
    let sink_records = Rc::clone(&recorded);
    let sink = ScenarioCompletionSink::from_recorder(move |_, draft, report| {
        sink_records.borrow_mut().push((draft, report));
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
    let mut scope = ScenarioScope::default();
    scope.install(plan).unwrap();
    (scope, recorded, control_id, mutation_id)
}

fn observed(value: i64) -> ObservedObservation {
    ObservedObservation::new(
        ObservationId::parse(OBSERVATION_ID).unwrap(),
        ObservationUnit::WorldUnits,
        ObservationValue::I64(value),
    )
}

fn control_artifacts() -> ScenarioArtifactSet {
    ScenarioArtifactSet::new(vec![ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse("control.reference").unwrap(),
        ArtifactLogicalPath::parse("controls/reference.txt").unwrap(),
        ArtifactMediaType::parse("text/plain").unwrap(),
        b"independent negative-control input",
    )])
    .unwrap()
}

#[test]
fn caught_control_derives_catalog_identity_source_and_mismatch() {
    let (mut scope, recorded, control_id, mutation_id) = control_scope(
        "runtime-control-caught-001",
        "runtime-control-caught-001.reference",
    );

    scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Caught,
            Some(vec![observed(EXPECTED_VALUE + 1)]),
            control_artifacts(),
        )
        .unwrap();
    scope.complete().unwrap();

    let records = recorded.borrow();
    let evidence = &records[0].0.negative_controls[0];
    assert_eq!(evidence.control_id(), &control_id);
    assert_eq!(evidence.mutation_id(), &mutation_id);
    assert_eq!(evidence.mutation().outcome(), MutationOutcome::Caught);
    assert_eq!(
        evidence.observation().unwrap().verdict(),
        ObservationVerdict::Mismatch
    );
    let MutationSource::ControlStimulus(stimulus) = evidence.mutation().source() else {
        panic!("catalog-bound controls must derive a control stimulus");
    };
    assert_eq!(stimulus.control_id(), &control_id);
    assert!(
        evidence
            .attempt()
            .artifacts()
            .get(&ScenarioArtifactId::parse("control.reference").unwrap())
            .is_some()
    );
}

#[test]
fn survived_control_requires_the_catalog_bound_match() {
    let (mut scope, recorded, control_id, _) = control_scope(
        "runtime-control-survived-001",
        "runtime-control-survived-001.reference",
    );

    scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Survived,
            Some(vec![observed(EXPECTED_VALUE)]),
            ScenarioArtifactSet::default(),
        )
        .unwrap();
    scope.complete().unwrap();

    let records = recorded.borrow();
    let evidence = &records[0].0.negative_controls[0];
    assert_eq!(evidence.mutation().outcome(), MutationOutcome::Survived);
    assert_eq!(
        evidence.observation().unwrap().verdict(),
        ObservationVerdict::Match
    );
}

#[test]
fn timeout_control_requires_an_unobserved_attempt() {
    let (mut scope, recorded, control_id, _) = control_scope(
        "runtime-control-timeout-001",
        "runtime-control-timeout-001.reference",
    );

    scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Timeout,
            None,
            ScenarioArtifactSet::default(),
        )
        .unwrap();
    scope.complete().unwrap();

    let records = recorded.borrow();
    let evidence = &records[0].0.negative_controls[0];
    assert_eq!(evidence.mutation().outcome(), MutationOutcome::Timeout);
    assert!(evidence.observation().is_none());
    assert!(evidence.attempt().observations().is_none());
}

#[test]
fn unviable_control_requires_an_unobserved_attempt() {
    let (mut scope, recorded, control_id, _) = control_scope(
        "runtime-control-unviable-001",
        "runtime-control-unviable-001.reference",
    );

    scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Unviable,
            None,
            ScenarioArtifactSet::default(),
        )
        .unwrap();
    scope.complete().unwrap();

    let records = recorded.borrow();
    let evidence = &records[0].0.negative_controls[0];
    assert_eq!(evidence.mutation().outcome(), MutationOutcome::Unviable);
    assert!(evidence.observation().is_none());
    assert!(evidence.attempt().observations().is_none());
}

#[test]
fn unknown_and_wrong_observation_controls_are_rejected() {
    let (mut scope, _, control_id, _) = control_scope(
        "runtime-control-invalid-001",
        "runtime-control-invalid-001.reference",
    );
    let foreign = NegativeControlId::parse("runtime-control-foreign-001.reference").unwrap();

    let unknown = scope
        .record_negative_control(
            &foreign,
            MutationOutcome::Timeout,
            None,
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(unknown.contains("absent from the scenario evidence policy"));

    let wrong_observation = ObservedObservation::new(
        ObservationId::parse("foreign.position-y").unwrap(),
        ObservationUnit::WorldUnits,
        ObservationValue::I64(EXPECTED_VALUE + 1),
    );
    let wrong = scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Caught,
            Some(vec![wrong_observation]),
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(
        wrong.contains("invalid negative-control observation set"),
        "{wrong}"
    );
    assert!(wrong.contains("foreign.position-y"), "{wrong}");
}

#[test]
fn outcome_and_observation_mismatches_are_rejected() {
    let (mut caught, _, caught_id, _) = control_scope(
        "runtime-control-caught-mismatch-001",
        "runtime-control-caught-mismatch-001.reference",
    );
    let caught_error = caught
        .record_negative_control(
            &caught_id,
            MutationOutcome::Caught,
            Some(vec![observed(EXPECTED_VALUE)]),
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(caught_error.contains("requires observation verdict `Mismatch`"));

    let (mut survived, _, survived_id, _) = control_scope(
        "runtime-control-survived-mismatch-001",
        "runtime-control-survived-mismatch-001.reference",
    );
    let survived_error = survived
        .record_negative_control(
            &survived_id,
            MutationOutcome::Survived,
            Some(vec![observed(EXPECTED_VALUE + 1)]),
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(survived_error.contains("requires observation verdict `Match`"));

    let (mut missing, _, missing_id, _) = control_scope(
        "runtime-control-missing-observation-001",
        "runtime-control-missing-observation-001.reference",
    );
    let missing_error = missing
        .record_negative_control(
            &missing_id,
            MutationOutcome::Caught,
            None,
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(missing_error.contains("requires a typed observation"));

    let (mut forbidden, _, forbidden_id, _) = control_scope(
        "runtime-control-forbidden-observation-001",
        "runtime-control-forbidden-observation-001.reference",
    );
    let forbidden_error = forbidden
        .record_negative_control(
            &forbidden_id,
            MutationOutcome::Timeout,
            Some(vec![observed(EXPECTED_VALUE + 1)]),
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(forbidden_error.contains("cannot carry observation"));
}

#[test]
fn duplicate_control_recording_is_rejected_without_erasing_the_first_attempt() {
    let (mut scope, recorded, control_id, _) = control_scope(
        "runtime-control-duplicate-001",
        "runtime-control-duplicate-001.reference",
    );

    scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Caught,
            Some(vec![observed(EXPECTED_VALUE + 1)]),
            ScenarioArtifactSet::default(),
        )
        .unwrap();
    let duplicate = scope
        .record_negative_control(
            &control_id,
            MutationOutcome::Caught,
            Some(vec![observed(EXPECTED_VALUE + 2)]),
            ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(duplicate.contains("recorded more than once"), "{duplicate}");

    scope.complete().unwrap();
    assert_eq!(recorded.borrow()[0].0.negative_controls.len(), 1);
}

#[test]
fn scenario_plan_rejects_a_cross_scenario_authority_transplant() {
    let first_metadata = control_metadata("runtime-control-authority-a-001");
    let first_execution = first_metadata.execution_ids().into_iter().next().unwrap();
    let second_metadata = control_metadata("runtime-control-authority-b-001");
    let second_execution = second_metadata.execution_ids().into_iter().next().unwrap();
    let second_control =
        NegativeControlId::parse("runtime-control-authority-b-001.reference").unwrap();
    let (second_policy, _) = control_policy("runtime-control-authority-b-001", &second_control);
    let foreign_authority = ScenarioEvidenceAuthority::for_test(
        second_execution.clone(),
        second_metadata,
        second_policy,
        ScenarioReviewStatus::Approved,
    );
    let fixture = identify_fixture_source(
        "falling_body",
        FixtureSourceKind::Local,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples"),
    )
    .unwrap();
    let decision = CapabilityExecutionDecision::for_test(first_execution.clone(), Vec::new());

    let error = ScenarioPlan::new(
        first_execution,
        first_metadata,
        foreign_authority,
        Some(fixture),
        decision,
        ScenarioCompletionSink::from_recorder(|_, _, _| Ok(())),
    )
    .unwrap_err();

    assert!(
        error.contains("sealed evidence authority identity"),
        "{error}"
    );
    assert!(error.contains(&second_execution.to_string()), "{error}");
}
