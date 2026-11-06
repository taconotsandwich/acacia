use acacia_validation::EvidenceDigest;

use super::{
    artifact::{
        ArtifactLogicalPath, ArtifactMediaType, ScenarioArtifact, ScenarioArtifactId,
        ScenarioArtifactSet,
    },
    observation::{
        AuthorityBindingError, ExpectedValueAuthority, ObservationContract,
        ObservationContractError, ObservationExpectation, ObservationId, ObservationRequirement,
        ObservationSetContract, ObservationSetError, ObservationUnit, ObservationValue,
        ObservationValueKind, ObservationVerdict, ObservedObservation,
    },
};

pub(super) fn observation_id(value: &str) -> ObservationId {
    ObservationId::parse(value).unwrap()
}

fn artifact_id(value: &str) -> ScenarioArtifactId {
    ScenarioArtifactId::parse(value).unwrap()
}

fn reviewed_authority() -> ExpectedValueAuthority {
    ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(b"reviewed source"))
}

pub(super) fn exact_contract(
    id: &str,
    requirement: ObservationRequirement,
    unit: ObservationUnit,
    expected: ObservationValue,
) -> ObservationContract {
    ObservationContract::new(
        observation_id(id),
        requirement,
        unit,
        ObservationExpectation::Exact(expected),
        reviewed_authority(),
    )
    .unwrap()
}

pub(super) fn observed(
    id: &str,
    unit: ObservationUnit,
    value: ObservationValue,
) -> ObservedObservation {
    ObservedObservation::new(observation_id(id), unit, value)
}

#[test]
fn observation_ids_are_canonical() {
    assert_eq!(
        observation_id("runtime.frame-count").as_str(),
        "runtime.frame-count"
    );
    for invalid in [
        "",
        "Runtime.frame",
        "runtime..frame",
        "-runtime",
        "runtime_1",
    ] {
        assert!(ObservationId::parse(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn checked_finalizer_reports_missing_unexpected_and_duplicate_ids() {
    let contract = ObservationSetContract::new(vec![
        exact_contract(
            "required-a",
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValue::U64(1),
        ),
        exact_contract(
            "required-b",
            ObservationRequirement::Required,
            ObservationUnit::Count,
            ObservationValue::U64(2),
        ),
    ])
    .unwrap();

    let error = contract
        .finalize(
            vec![
                observed(
                    "required-a",
                    ObservationUnit::Count,
                    ObservationValue::U64(1),
                ),
                observed(
                    "required-a",
                    ObservationUnit::Count,
                    ObservationValue::U64(1),
                ),
                observed(
                    "unexpected",
                    ObservationUnit::Count,
                    ObservationValue::U64(3),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap_err();

    assert_eq!(
        error,
        ObservationSetError::Inventory {
            missing: vec![observation_id("required-b")],
            unexpected: vec![observation_id("unexpected")],
            duplicate: vec![observation_id("required-a")],
        }
    );
}

#[test]
fn optional_observations_may_be_absent_without_this_layer_claiming_scenario_pass() {
    let contract = ObservationSetContract::new(vec![
        exact_contract(
            "required",
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationValue::Bool(true),
        ),
        exact_contract(
            "optional",
            ObservationRequirement::Optional,
            ObservationUnit::Unitless,
            ObservationValue::Bool(true),
        ),
    ])
    .unwrap();

    let without_optional = contract
        .finalize(
            vec![observed(
                "required",
                ObservationUnit::Unitless,
                ObservationValue::Bool(true),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    assert_eq!(without_optional.observations().len(), 1);
    assert_eq!(
        without_optional.is_match(&observation_id("required")),
        Some(true)
    );
    assert_eq!(without_optional.is_match(&observation_id("optional")), None);

    let present = contract
        .finalize(
            vec![
                observed(
                    "required",
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(true),
                ),
                observed(
                    "optional",
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(true),
                ),
            ],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    assert_eq!(present.is_match(&observation_id("required")), Some(true));
    assert_eq!(present.is_match(&observation_id("optional")), Some(true));
}

#[test]
fn verdict_is_computed_and_cannot_be_supplied_by_the_caller() {
    let contract = ObservationSetContract::new(vec![exact_contract(
        "frame",
        ObservationRequirement::Required,
        ObservationUnit::Frames,
        ObservationValue::U64(5),
    )])
    .unwrap();
    let result = contract
        .finalize(
            vec![observed(
                "frame",
                ObservationUnit::Frames,
                ObservationValue::U64(4),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();

    assert_eq!(
        result.observations()[0].verdict(),
        ObservationVerdict::Mismatch
    );
    assert_eq!(result.is_match(&observation_id("frame")), Some(false));
}

#[test]
fn every_closed_expectation_computes_match_and_mismatch_internally() {
    let cases = [
        (
            ObservationExpectation::Exact(ObservationValue::U64(10)),
            ObservationValue::U64(10),
            ObservationValue::U64(11),
        ),
        (
            ObservationExpectation::WithinAbsolute {
                expected: ObservationValue::U64(10),
                tolerance: ObservationValue::U64(2),
            },
            ObservationValue::U64(12),
            ObservationValue::U64(13),
        ),
        (
            ObservationExpectation::AtLeast(ObservationValue::U64(10)),
            ObservationValue::U64(10),
            ObservationValue::U64(9),
        ),
        (
            ObservationExpectation::AtMost(ObservationValue::U64(10)),
            ObservationValue::U64(10),
            ObservationValue::U64(11),
        ),
        (
            ObservationExpectation::BetweenInclusive {
                minimum: ObservationValue::U64(8),
                maximum: ObservationValue::U64(10),
            },
            ObservationValue::U64(8),
            ObservationValue::U64(11),
        ),
    ];

    for (expectation, matching, mismatching) in cases {
        let contract = ObservationSetContract::new(vec![
            ObservationContract::new(
                observation_id("value"),
                ObservationRequirement::Required,
                ObservationUnit::Count,
                expectation,
                reviewed_authority(),
            )
            .unwrap(),
        ])
        .unwrap();
        assert_eq!(
            contract
                .finalize(
                    vec![observed("value", ObservationUnit::Count, matching)],
                    &ScenarioArtifactSet::default(),
                )
                .unwrap()
                .is_match(&observation_id("value")),
            Some(true)
        );
        assert_eq!(
            contract
                .finalize(
                    vec![observed("value", ObservationUnit::Count, mismatching,)],
                    &ScenarioArtifactSet::default(),
                )
                .unwrap()
                .is_match(&observation_id("value")),
            Some(false)
        );
    }
}

#[test]
fn exact_float_observations_compare_canonical_bits() {
    let contract = ObservationSetContract::new(vec![exact_contract(
        "value",
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationValue::from_f32(0.0),
    )])
    .unwrap();
    let negative_zero = contract
        .finalize(
            vec![observed(
                "value",
                ObservationUnit::Unitless,
                ObservationValue::from_f32(-0.0),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap();
    assert_eq!(
        negative_zero.is_match(&observation_id("value")),
        Some(false)
    );
}

#[test]
fn observed_value_kind_and_unit_must_match_the_contract() {
    let contract = ObservationSetContract::new(vec![exact_contract(
        "frame",
        ObservationRequirement::Required,
        ObservationUnit::Frames,
        ObservationValue::U64(5),
    )])
    .unwrap();

    let kind_error = contract
        .finalize(
            vec![observed(
                "frame",
                ObservationUnit::Frames,
                ObservationValue::I64(5),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(matches!(
        kind_error,
        ObservationSetError::InvalidObservation {
            source: super::observation::ObservationEvaluationError::ValueKindMismatch {
                expected: ObservationValueKind::U64,
                actual: ObservationValueKind::I64,
            },
            ..
        }
    ));

    let unit_error = contract
        .finalize(
            vec![observed(
                "frame",
                ObservationUnit::Seconds,
                ObservationValue::U64(5),
            )],
            &ScenarioArtifactSet::default(),
        )
        .unwrap_err();
    assert!(matches!(
        unit_error,
        ObservationSetError::InvalidObservation {
            source: super::observation::ObservationEvaluationError::UnitMismatch {
                expected: ObservationUnit::Frames,
                actual: ObservationUnit::Seconds,
            },
            ..
        }
    ));
}

#[test]
fn nonnumeric_values_reject_measurement_units() {
    let error = ObservationContract::new(
        observation_id("label"),
        ObservationRequirement::Required,
        ObservationUnit::Bytes,
        ObservationExpectation::Exact(ObservationValue::Text("value".to_owned())),
        reviewed_authority(),
    )
    .unwrap_err();
    assert_eq!(
        error,
        ObservationContractError::UnitKindMismatch {
            unit: ObservationUnit::Bytes,
            kind: ObservationValueKind::Text,
        }
    );
}

#[test]
fn absolute_tolerance_must_be_finite_positive_and_kind_exact() {
    let make = |tolerance| {
        ObservationContract::new(
            observation_id("position"),
            ObservationRequirement::Required,
            ObservationUnit::WorldUnits,
            ObservationExpectation::WithinAbsolute {
                expected: ObservationValue::from_f32(10.0),
                tolerance,
            },
            reviewed_authority(),
        )
    };

    assert_eq!(
        make(ObservationValue::from_f32(f32::NAN)).unwrap_err(),
        ObservationContractError::NonFiniteTolerance
    );
    assert_eq!(
        make(ObservationValue::from_f32(f32::INFINITY)).unwrap_err(),
        ObservationContractError::NonFiniteTolerance
    );
    assert_eq!(
        make(ObservationValue::from_f32(0.0)).unwrap_err(),
        ObservationContractError::NonPositiveTolerance
    );
    assert_eq!(
        make(ObservationValue::from_f32(-0.1)).unwrap_err(),
        ObservationContractError::NonPositiveTolerance
    );
    assert!(matches!(
        make(ObservationValue::F64Bits(0.1_f64.to_bits())).unwrap_err(),
        ObservationContractError::MixedValueKinds { .. }
    ));
}

#[test]
fn artifact_authority_must_resolve_to_the_exact_captured_digest() {
    let authority_id = artifact_id("reviewed-projection");
    let expected_digest = EvidenceDigest::from_bytes(b"expected");
    let contract = ObservationSetContract::new(vec![
        ObservationContract::new(
            observation_id("projection"),
            ObservationRequirement::Required,
            ObservationUnit::Unitless,
            ObservationExpectation::Exact(ObservationValue::Bool(true)),
            ExpectedValueAuthority::independent_artifact(
                authority_id.clone(),
                expected_digest.clone(),
            ),
        )
        .unwrap(),
    ])
    .unwrap();
    let actual = vec![observed(
        "projection",
        ObservationUnit::Unitless,
        ObservationValue::Bool(true),
    )];

    assert!(matches!(
        contract
            .finalize(actual.clone(), &ScenarioArtifactSet::default())
            .unwrap_err(),
        ObservationSetError::UnboundAuthority {
            source: AuthorityBindingError::ArtifactMissing { .. },
            ..
        }
    ));

    let wrong_artifact = ScenarioArtifact::from_bytes(
        authority_id.clone(),
        ArtifactLogicalPath::parse("oracle/projection.json").unwrap(),
        ArtifactMediaType::parse("application/json").unwrap(),
        b"wrong",
    );
    assert!(matches!(
        contract
            .finalize(
                actual,
                &ScenarioArtifactSet::new(vec![wrong_artifact]).unwrap()
            )
            .unwrap_err(),
        ObservationSetError::UnboundAuthority {
            source: AuthorityBindingError::ArtifactDigestMismatch { .. },
            ..
        }
    ));

    let matching_artifact = ScenarioArtifact::from_bytes(
        authority_id,
        ArtifactLogicalPath::parse("oracle/projection.json").unwrap(),
        ArtifactMediaType::parse("application/json").unwrap(),
        b"expected",
    );
    assert_eq!(
        contract
            .finalize(
                vec![observed(
                    "projection",
                    ObservationUnit::Unitless,
                    ObservationValue::Bool(true),
                )],
                &ScenarioArtifactSet::new(vec![matching_artifact]).unwrap(),
            )
            .unwrap()
            .is_match(&observation_id("projection")),
        Some(true)
    );
}
