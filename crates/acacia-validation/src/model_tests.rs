use crate::{
    EvidenceDefinitionId, EvidenceDefinitionIdError, OracleClass, RequirementId, RequirementIdError,
};

#[test]
fn requirement_ids_use_a_stable_machine_format() {
    let id = RequirementId::parse("build.artifact.matches-target-format").unwrap();
    assert_eq!(id.as_str(), "build.artifact.matches-target-format");

    assert_eq!(
        RequirementId::parse("too-short").unwrap_err(),
        RequirementIdError::TooFewSegments
    );
    assert_eq!(
        RequirementId::parse("Build.artifact.format").unwrap_err(),
        RequirementIdError::InvalidCharacter('B')
    );
    assert_eq!(
        RequirementId::parse("build..format").unwrap_err(),
        RequirementIdError::EmptySegment
    );
}

#[test]
fn evidence_definition_ids_use_a_stable_machine_format() {
    let id = EvidenceDefinitionId::parse("acceptance.runtime-play-smoke-001").unwrap();
    assert_eq!(id.as_str(), "acceptance.runtime-play-smoke-001");

    assert_eq!(
        EvidenceDefinitionId::parse("one-segment").unwrap_err(),
        EvidenceDefinitionIdError::TooFewSegments
    );
    assert_eq!(
        EvidenceDefinitionId::parse("Acceptance.smoke").unwrap_err(),
        EvidenceDefinitionIdError::InvalidCharacter('A')
    );
}

#[test]
fn oracle_classes_use_a_stable_machine_format() {
    assert_eq!(
        OracleClass::ALL.map(OracleClass::as_str),
        [
            "property",
            "reference-model",
            "round-trip",
            "structural-inspection",
            "scenario",
            "state-transition",
            "metamorphic",
            "regression-snapshot",
            "external-conformance",
            "human-review",
        ]
    );
    for class in OracleClass::ALL {
        assert_eq!(class.as_str().parse::<OracleClass>().unwrap(), class);
    }
    assert_eq!(
        "self-confirming"
            .parse::<OracleClass>()
            .unwrap_err()
            .to_string(),
        "unknown oracle class `self-confirming`"
    );
}
