use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, MutationId, NegativeControl, NegativeControlId, OracleId,
};

use super::ScenarioEvidencePolicy;
use crate::evidence::{
    ExpectedValueAuthority, ObservationContract, ObservationExpectation, ObservationId,
    ObservationRequirement, ObservationSetContract, ObservationUnit, ObservationValue,
    ScenarioArtifactId,
};

#[test]
fn policy_digest_binds_expectation_tolerance_unit_authority_and_controls() {
    let base = digest_policy(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        reviewed_authority("authority-a"),
        "reverse the sign",
    );
    let changed_expectation = digest_policy(
        ObservationUnit::WorldUnits,
        11.0,
        0.25,
        reviewed_authority("authority-a"),
        "reverse the sign",
    );
    let changed_tolerance = digest_policy(
        ObservationUnit::WorldUnits,
        10.0,
        0.5,
        reviewed_authority("authority-a"),
        "reverse the sign",
    );
    let changed_unit = digest_policy(
        ObservationUnit::WorldUnitsPerSecond,
        10.0,
        0.25,
        reviewed_authority("authority-a"),
        "reverse the sign",
    );
    let changed_authority = digest_policy(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        reviewed_authority("authority-b"),
        "reverse the sign",
    );
    let changed_authority_kind = digest_policy(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        ExpectedValueAuthority::independent_artifact(
            ScenarioArtifactId::parse("expected-position").unwrap(),
            EvidenceDigest::from_bytes(b"authority-a"),
        ),
        "reverse the sign",
    );
    let changed_control = digest_policy(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        reviewed_authority("authority-a"),
        "substitute zero",
    );
    let changed_control_id = digest_policy_with_control(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        reviewed_authority("authority-a"),
        negative_control(
            "control.other",
            "mutation.digest-policy",
            "oracle.digest-policy",
            "reverse the sign",
        ),
    );
    let changed_mutation_id = digest_policy_with_control(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        reviewed_authority("authority-a"),
        negative_control(
            "control.digest-policy",
            "mutation.other",
            "oracle.digest-policy",
            "reverse the sign",
        ),
    );
    let mut expected_detection = negative_control(
        "control.digest-policy",
        "mutation.digest-policy",
        "oracle.digest-policy",
        "reverse the sign",
    );
    expected_detection.expected_detection = "the independent model rejects the result".to_owned();
    let changed_expected_detection = digest_policy_with_control(
        ObservationUnit::WorldUnits,
        10.0,
        0.25,
        reviewed_authority("authority-a"),
        expected_detection,
    );

    for changed in [
        changed_expectation,
        changed_tolerance,
        changed_unit,
        changed_authority,
        changed_authority_kind,
        changed_control,
        changed_control_id,
        changed_mutation_id,
        changed_expected_detection,
    ] {
        assert_ne!(base, changed);
    }
}

fn digest_policy(
    unit: ObservationUnit,
    expected: f64,
    tolerance: f64,
    authority: ExpectedValueAuthority,
    mutation: &str,
) -> EvidenceDigest {
    digest_policy_with_control(
        unit,
        expected,
        tolerance,
        authority,
        negative_control(
            "control.digest-policy",
            "mutation.digest-policy",
            "oracle.digest-policy",
            mutation,
        ),
    )
}

fn digest_policy_with_control(
    unit: ObservationUnit,
    expected: f64,
    tolerance: f64,
    authority: ExpectedValueAuthority,
    control: NegativeControl,
) -> EvidenceDigest {
    let observation_id = ObservationId::parse("physics.position-y").unwrap();
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.digest-policy").unwrap(),
        OracleId::parse("oracle.digest-policy").unwrap(),
        vec![observation_id.clone()],
        ObservationSetContract::new(vec![ObservationContract::new(
            observation_id,
            ObservationRequirement::Required,
            unit,
            ObservationExpectation::WithinAbsolute {
                expected: ObservationValue::from_f64(expected),
                tolerance: ObservationValue::from_f64(tolerance),
            },
            authority,
        )
        .unwrap()])
        .unwrap(),
        vec![control],
    )
    .unwrap()
    .digest()
}

fn reviewed_authority(value: &str) -> ExpectedValueAuthority {
    ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(value.as_bytes()))
}

fn negative_control(
    id: &str,
    mutation: &str,
    oracle: &str,
    mutation_description: &str,
) -> NegativeControl {
    NegativeControl {
        id: NegativeControlId::parse(id).unwrap(),
        oracle_id: OracleId::parse(oracle).unwrap(),
        mutation_id: MutationId::parse(mutation).unwrap(),
        mutation: mutation_description.to_owned(),
        expected_detection: "the bound oracle observation mismatches".to_owned(),
    }
}
