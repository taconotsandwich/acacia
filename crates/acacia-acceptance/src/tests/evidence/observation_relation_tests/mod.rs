use super::{
    artifact::ScenarioArtifactSet,
    observation::{
        ObservationContract, ObservationContractError, ObservationEvaluationError,
        ObservationRequirement, ObservationSetContract, ObservationSetError, ObservationUnit,
        ObservationValue, ObservationValueKind,
    },
    observation_tests::{exact_contract, observation_id, observed},
};

#[test]
fn relational_expectation_requires_a_declared_and_observed_reference() {
    let undeclared = ObservationSetContract::new(vec![
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Optional,
            ObservationUnit::Count,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(
        undeclared,
        ObservationSetError::RelationalContractMissing { .. }
    ));

    let required_to_optional = ObservationSetContract::new(vec![
        exact_contract(
            "reference",
            ObservationRequirement::Optional,
            ObservationUnit::Count,
            ObservationValue::U64(1),
        ),
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(
        required_to_optional,
        ObservationSetError::RelationalRequirementMismatch { .. }
    ));

    let missing_observation = ObservationSetContract::new(vec![
        exact_contract(
            "reference",
            ObservationRequirement::Optional,
            ObservationUnit::Count,
            ObservationValue::U64(1),
        ),
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Optional,
            ObservationUnit::Count,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap();
    assert!(matches!(
        missing_observation
            .finalize(
                vec![observed(
                    "dependent",
                    ObservationUnit::Count,
                    ObservationValue::U64(1),
                )],
                &ScenarioArtifactSet::default(),
            )
            .unwrap_err(),
        ObservationSetError::RelationalObservationMissing { .. }
    ));
}

#[test]
fn relational_expectation_is_acyclic_and_compares_exact_typed_actuals() {
    let cycle = ObservationSetContract::new(vec![
        ObservationContract::matches_observation(
            observation_id("a"),
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValueKind::U64,
            observation_id("b"),
        )
        .unwrap(),
        ObservationContract::matches_observation(
            observation_id("b"),
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValueKind::U64,
            observation_id("a"),
        )
        .unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(cycle, ObservationSetError::RelationalCycle { .. }));

    let relation = ObservationSetContract::new(vec![
        exact_contract(
            "reference",
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValue::U64(2),
        ),
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap();
    let unequal = relation
        .finalize(
            vec![
                observed(
                    "reference",
                    ObservationUnit::Count,
                    ObservationValue::U64(2),
                ),
                observed(
                    "dependent",
                    ObservationUnit::Count,
                    ObservationValue::U64(1),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    assert_eq!(unequal.is_match(&observation_id("reference")), Some(true));
    assert_eq!(unequal.is_match(&observation_id("dependent")), Some(false));

    let equal = relation
        .finalize(
            vec![
                observed(
                    "reference",
                    ObservationUnit::Count,
                    ObservationValue::U64(2),
                ),
                observed(
                    "dependent",
                    ObservationUnit::Count,
                    ObservationValue::U64(2),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    assert_eq!(equal.is_match(&observation_id("dependent")), Some(true));
    assert!(
        equal
            .observation(&observation_id("dependent"))
            .unwrap()
            .contract()
            .authority()
            .is_none()
    );
}

#[test]
fn relational_contract_closes_unit_kind_and_presence_semantics() {
    let unit_error = ObservationSetContract::new(vec![
        exact_contract(
            "reference",
            ObservationRequirement::Required,
            ObservationUnit::Seconds,
            ObservationValue::U64(1),
        ),
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Required,
            ObservationUnit::Frames,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(
        unit_error,
        ObservationSetError::RelationalContractUnitMismatch { .. }
    ));

    let kind_error = ObservationSetContract::new(vec![
        exact_contract(
            "reference",
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValue::I64(1),
        ),
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap_err();
    assert!(matches!(
        kind_error,
        ObservationSetError::RelationalContractValueKindMismatch { .. }
    ));

    assert_eq!(
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValueKind::Bool,
            observation_id("reference"),
        )
        .unwrap_err(),
        ObservationContractError::UnitKindMismatch {
            unit: ObservationUnit::Count,
            kind: ObservationValueKind::Bool,
        }
    );
}

#[test]
fn relational_runtime_rejects_substituted_value_kinds() {
    let relation = ObservationSetContract::new(vec![
        exact_contract(
            "reference",
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValue::U64(1),
        ),
        ObservationContract::matches_observation(
            observation_id("dependent"),
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValueKind::U64,
            observation_id("reference"),
        )
        .unwrap(),
    ])
    .unwrap();

    let wrong_kind = relation
        .finalize(
            vec![
                observed(
                    "reference",
                    ObservationUnit::Unitless,
                    ObservationValue::Text("same".to_owned()),
                ),
                observed(
                    "dependent",
                    ObservationUnit::Unitless,
                    ObservationValue::Text("same".to_owned()),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(matches!(
        wrong_kind,
        ObservationSetError::InvalidObservation {
            source: ObservationEvaluationError::ValueKindMismatch {
                expected: ObservationValueKind::U64,
                actual: ObservationValueKind::Text,
            },
            ..
        }
    ));
}
