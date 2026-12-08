use acacia_validation::{MutationOutcome, ValidationOutcome};

use super::report_mapping::{aggregate_complete_control_outcomes, aggregate_scenario_outcomes};

#[test]
fn canonical_row_precedence_is_failed_disputed_unavailable_skipped_passed() {
    use crate::ScenarioOutcome::{Disputed, Failed, Passed, Skipped, Unavailable};

    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped, Unavailable, Disputed, Failed]),
        ValidationOutcome::Failed
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped, Unavailable, Disputed]),
        ValidationOutcome::Disputed
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped, Unavailable]),
        ValidationOutcome::Unavailable
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped]),
        ValidationOutcome::Skipped
    );
    assert_eq!(aggregate_scenario_outcomes(&[Passed]), ValidationOutcome::Passed);
}

#[test]
fn outline_control_projection_requires_every_row_and_uses_red_precedence() {
    use MutationOutcome::{Caught, Survived, Timeout, Unviable};

    assert_eq!(aggregate_complete_control_outcomes(&[Some(Caught), None]), None);
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Caught), Some(Timeout)]),
        Some(Timeout)
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Timeout), Some(Unviable)]),
        Some(Unviable)
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Unviable), Some(Survived)]),
        Some(Survived)
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Caught), Some(Caught)]),
        Some(Caught)
    );
}

#[test]
fn contract_matches_requires_every_observation_contract_field() {
    use acacia_validation::EvidenceDigest;

    use crate::{
        ExpectedValueAuthority, ExpectedValueAuthorityKind, ObservationContract, ObservationExpectation, ObservationId,
        ObservationRequirement, ObservationUnit, ObservationValue, ObservationValueKind,
        evidence::{QualificationExpectedValueAuthority, QualificationObservationContract},
    };

    let expected = ObservationContract::new(
        ObservationId::parse("value").unwrap(),
        ObservationRequirement::Required,
        ObservationUnit::Count,
        ObservationExpectation::Exact(ObservationValue::U64(1)),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(b"reviewed source")),
    )
    .unwrap();
    let authority = expected.authority().unwrap();
    let actual = QualificationObservationContract {
        observation_id: expected.id().clone(),
        requirement: expected.requirement(),
        unit: expected.unit(),
        value_kind: expected.value_kind(),
        expectation: expected.expectation().clone(),
        authority: Some(QualificationExpectedValueAuthority {
            kind: ExpectedValueAuthorityKind::ReviewedLiteral,
            artifact_id: authority.artifact_id().cloned(),
            digest: authority.source_digest().unwrap().clone(),
        }),
    };
    assert!(super::report_mapping::contract_matches(&actual, &expected));

    let mut wrong_id = actual.clone();
    wrong_id.observation_id = ObservationId::parse("other").unwrap();
    assert!(!super::report_mapping::contract_matches(&wrong_id, &expected));

    let mut wrong_requirement = actual.clone();
    wrong_requirement.requirement = ObservationRequirement::Optional;
    assert!(!super::report_mapping::contract_matches(&wrong_requirement, &expected));

    let mut wrong_unit = actual.clone();
    wrong_unit.unit = ObservationUnit::Bytes;
    assert!(!super::report_mapping::contract_matches(&wrong_unit, &expected));

    let mut wrong_kind = actual.clone();
    wrong_kind.value_kind = ObservationValueKind::I64;
    assert!(!super::report_mapping::contract_matches(&wrong_kind, &expected));

    let mut wrong_expectation = actual.clone();
    wrong_expectation.expectation = ObservationExpectation::Exact(ObservationValue::U64(2));
    assert!(!super::report_mapping::contract_matches(&wrong_expectation, &expected));

    let mut wrong_authority = actual;
    wrong_authority.authority = None;
    assert!(!super::report_mapping::contract_matches(&wrong_authority, &expected));
}
