use acacia_validation::EvidenceDigest;

use crate::{
    ExpectedValueAuthorityKind, ObservationExpectation, ObservationId, ObservationRequirement,
    ObservationUnit, ObservationValue, ObservationValueKind, ObservationVerdict,
    ScenarioArtifactId,
};

use super::super::observation::{
    WireExpectedValueAuthority, WireObservationContract, WireObservationExpectation,
    WireObservationRequirement, WireObservationUnit, WireObservationValue,
    WireObservationValueKind, WireObservationVerdict, WireRawObservation, WireValidatedObservation,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationExpectedValueAuthority {
    pub(crate) kind: ExpectedValueAuthorityKind,
    pub(crate) artifact_id: Option<ScenarioArtifactId>,
    pub(crate) digest: EvidenceDigest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationObservationContract {
    pub(crate) observation_id: ObservationId,
    pub(crate) requirement: ObservationRequirement,
    pub(crate) unit: ObservationUnit,
    pub(crate) value_kind: ObservationValueKind,
    pub(crate) expectation: ObservationExpectation,
    pub(crate) authority: Option<QualificationExpectedValueAuthority>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationRawObservation {
    pub(crate) observation_id: ObservationId,
    pub(crate) unit: ObservationUnit,
    pub(crate) value: ObservationValue,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationValidatedObservation {
    pub(crate) contract: QualificationObservationContract,
    pub(crate) actual: ObservationValue,
    pub(crate) verdict: ObservationVerdict,
}

pub(super) fn raw(value: &WireRawObservation) -> Result<QualificationRawObservation, String> {
    Ok(QualificationRawObservation {
        observation_id: observation_id(&value.observation_id)?,
        unit: unit(value.unit),
        value: observation_value(&value.value),
    })
}

pub(super) fn validated(
    value: &WireValidatedObservation,
) -> Result<QualificationValidatedObservation, String> {
    Ok(QualificationValidatedObservation {
        contract: contract(&value.contract)?,
        actual: observation_value(&value.actual),
        verdict: verdict(value.verdict),
    })
}

fn contract(value: &WireObservationContract) -> Result<QualificationObservationContract, String> {
    Ok(QualificationObservationContract {
        observation_id: observation_id(&value.observation_id)?,
        requirement: requirement(value.requirement),
        unit: unit(value.unit),
        value_kind: value_kind(value.value_kind),
        expectation: expectation(&value.expectation)?,
        authority: value.authority.as_ref().map(authority).transpose()?,
    })
}

fn authority(
    value: &WireExpectedValueAuthority,
) -> Result<QualificationExpectedValueAuthority, String> {
    let (kind, artifact_id, digest) = match value {
        WireExpectedValueAuthority::ReviewedLiteral { source_digest } => (
            ExpectedValueAuthorityKind::ReviewedLiteral,
            None,
            source_digest.clone(),
        ),
        WireExpectedValueAuthority::FixtureArtifact {
            artifact_id,
            digest,
        } => (
            ExpectedValueAuthorityKind::FixtureArtifact,
            Some(parse_artifact_id(artifact_id)?),
            digest.clone(),
        ),
        WireExpectedValueAuthority::IndependentArtifact {
            artifact_id,
            digest,
        } => (
            ExpectedValueAuthorityKind::IndependentArtifact,
            Some(parse_artifact_id(artifact_id)?),
            digest.clone(),
        ),
        WireExpectedValueAuthority::ExternalArtifact {
            artifact_id,
            digest,
        } => (
            ExpectedValueAuthorityKind::ExternalArtifact,
            Some(parse_artifact_id(artifact_id)?),
            digest.clone(),
        ),
        WireExpectedValueAuthority::HumanJudgmentArtifact {
            artifact_id,
            digest,
        } => (
            ExpectedValueAuthorityKind::HumanJudgmentArtifact,
            Some(parse_artifact_id(artifact_id)?),
            digest.clone(),
        ),
    };
    Ok(QualificationExpectedValueAuthority {
        kind,
        artifact_id,
        digest,
    })
}

fn expectation(value: &WireObservationExpectation) -> Result<ObservationExpectation, String> {
    Ok(match value {
        WireObservationExpectation::Exact { expected } => {
            ObservationExpectation::Exact(observation_value(expected))
        }
        WireObservationExpectation::WithinAbsolute {
            expected,
            tolerance,
        } => ObservationExpectation::WithinAbsolute {
            expected: observation_value(expected),
            tolerance: observation_value(tolerance),
        },
        WireObservationExpectation::AtLeast { minimum } => {
            ObservationExpectation::AtLeast(observation_value(minimum))
        }
        WireObservationExpectation::AtMost { maximum } => {
            ObservationExpectation::AtMost(observation_value(maximum))
        }
        WireObservationExpectation::BetweenInclusive { minimum, maximum } => {
            ObservationExpectation::BetweenInclusive {
                minimum: observation_value(minimum),
                maximum: observation_value(maximum),
            }
        }
        WireObservationExpectation::MatchesObservation {
            reference_observation_id,
        } => ObservationExpectation::MatchesObservation(observation_id(reference_observation_id)?),
    })
}

fn observation_value(value: &WireObservationValue) -> ObservationValue {
    match value {
        WireObservationValue::Bool(value) => ObservationValue::Bool(*value),
        WireObservationValue::I64(value) => ObservationValue::I64(*value),
        WireObservationValue::U64(value) => ObservationValue::U64(*value),
        WireObservationValue::F32Bits(value) => ObservationValue::F32Bits(*value),
        WireObservationValue::F64Bits(value) => ObservationValue::F64Bits(*value),
        WireObservationValue::Text(value) => ObservationValue::Text(value.clone()),
        WireObservationValue::EvidenceDigest(value) => {
            ObservationValue::EvidenceDigest(value.clone())
        }
    }
}

pub(super) const fn unit(value: WireObservationUnit) -> ObservationUnit {
    match value {
        WireObservationUnit::Unitless => ObservationUnit::Unitless,
        WireObservationUnit::Count => ObservationUnit::Count,
        WireObservationUnit::Bytes => ObservationUnit::Bytes,
        WireObservationUnit::Frames => ObservationUnit::Frames,
        WireObservationUnit::Seconds => ObservationUnit::Seconds,
        WireObservationUnit::Pixels => ObservationUnit::Pixels,
        WireObservationUnit::Degrees => ObservationUnit::Degrees,
        WireObservationUnit::Radians => ObservationUnit::Radians,
        WireObservationUnit::WorldUnits => ObservationUnit::WorldUnits,
        WireObservationUnit::WorldUnitsPerSecond => ObservationUnit::WorldUnitsPerSecond,
        WireObservationUnit::WorldUnitsPerSecondSquared => {
            ObservationUnit::WorldUnitsPerSecondSquared
        }
    }
}

pub(super) const fn value_kind(value: WireObservationValueKind) -> ObservationValueKind {
    match value {
        WireObservationValueKind::Bool => ObservationValueKind::Bool,
        WireObservationValueKind::I64 => ObservationValueKind::I64,
        WireObservationValueKind::U64 => ObservationValueKind::U64,
        WireObservationValueKind::F32Bits => ObservationValueKind::F32Bits,
        WireObservationValueKind::F64Bits => ObservationValueKind::F64Bits,
        WireObservationValueKind::Text => ObservationValueKind::Text,
        WireObservationValueKind::EvidenceDigest => ObservationValueKind::EvidenceDigest,
    }
}

const fn requirement(value: WireObservationRequirement) -> ObservationRequirement {
    match value {
        WireObservationRequirement::Required => ObservationRequirement::Required,
        WireObservationRequirement::Optional => ObservationRequirement::Optional,
    }
}

const fn verdict(value: WireObservationVerdict) -> ObservationVerdict {
    match value {
        WireObservationVerdict::Match => ObservationVerdict::Match,
        WireObservationVerdict::Mismatch => ObservationVerdict::Mismatch,
    }
}

pub(super) fn observation_id(value: &str) -> Result<ObservationId, String> {
    ObservationId::parse(value)
        .map_err(|error| format!("invalid projected observation ID: {error}"))
}

fn parse_artifact_id(value: &str) -> Result<ScenarioArtifactId, String> {
    ScenarioArtifactId::parse(value)
        .map_err(|error| format!("invalid projected artifact ID: {error}"))
}
