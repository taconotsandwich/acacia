use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use crate::{
    ObservationExpectation, ObservationRequirement, ObservationUnit, ObservationValue,
    ObservationValueKind, ObservationVerdict, ObservedObservation, TypedObservation,
};

mod contract;
mod value_validation;
pub(in crate::evidence::format::wire) use contract::{
    WireExpectedValueAuthority, WireObservationContract,
};
use value_validation::{less_than_or_equal, within_absolute};

use super::fixture::WireArtifact;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireObservationUnit {
    Unitless,
    Count,
    Bytes,
    Frames,
    Seconds,
    Pixels,
    Degrees,
    Radians,
    WorldUnits,
    WorldUnitsPerSecond,
    WorldUnitsPerSecondSquared,
}

impl From<ObservationUnit> for WireObservationUnit {
    fn from(value: ObservationUnit) -> Self {
        match value {
            ObservationUnit::Unitless => Self::Unitless,
            ObservationUnit::Count => Self::Count,
            ObservationUnit::Bytes => Self::Bytes,
            ObservationUnit::Frames => Self::Frames,
            ObservationUnit::Seconds => Self::Seconds,
            ObservationUnit::Pixels => Self::Pixels,
            ObservationUnit::Degrees => Self::Degrees,
            ObservationUnit::Radians => Self::Radians,
            ObservationUnit::WorldUnits => Self::WorldUnits,
            ObservationUnit::WorldUnitsPerSecond => Self::WorldUnitsPerSecond,
            ObservationUnit::WorldUnitsPerSecondSquared => Self::WorldUnitsPerSecondSquared,
        }
    }
}

impl WireObservationUnit {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Unitless => "unitless",
            Self::Count => "count",
            Self::Bytes => "bytes",
            Self::Frames => "frames",
            Self::Seconds => "seconds",
            Self::Pixels => "pixels",
            Self::Degrees => "degrees",
            Self::Radians => "radians",
            Self::WorldUnits => "world-units",
            Self::WorldUnitsPerSecond => "world-units-per-second",
            Self::WorldUnitsPerSecondSquared => "world-units-per-second-squared",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireObservationValueKind {
    Bool,
    I64,
    U64,
    F32Bits,
    F64Bits,
    Text,
    EvidenceDigest,
}

impl From<ObservationValueKind> for WireObservationValueKind {
    fn from(value: ObservationValueKind) -> Self {
        match value {
            ObservationValueKind::Bool => Self::Bool,
            ObservationValueKind::I64 => Self::I64,
            ObservationValueKind::U64 => Self::U64,
            ObservationValueKind::F32Bits => Self::F32Bits,
            ObservationValueKind::F64Bits => Self::F64Bits,
            ObservationValueKind::Text => Self::Text,
            ObservationValueKind::EvidenceDigest => Self::EvidenceDigest,
        }
    }
}

impl WireObservationValueKind {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::I64 => "i64",
            Self::U64 => "u64",
            Self::F32Bits => "f32-bits",
            Self::F64Bits => "f64-bits",
            Self::Text => "text",
            Self::EvidenceDigest => "evidence-digest",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
pub(super) enum WireObservationValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    F32Bits(u32),
    F64Bits(u64),
    Text(String),
    EvidenceDigest(EvidenceDigest),
}

impl WireObservationValue {
    pub(super) fn from_value(value: &ObservationValue) -> Self {
        match value {
            ObservationValue::Bool(value) => Self::Bool(*value),
            ObservationValue::I64(value) => Self::I64(*value),
            ObservationValue::U64(value) => Self::U64(*value),
            ObservationValue::F32Bits(value) => Self::F32Bits(*value),
            ObservationValue::F64Bits(value) => Self::F64Bits(*value),
            ObservationValue::Text(value) => Self::Text(value.clone()),
            ObservationValue::EvidenceDigest(value) => Self::EvidenceDigest(value.clone()),
        }
    }

    pub(super) const fn kind(&self) -> WireObservationValueKind {
        match self {
            Self::Bool(_) => WireObservationValueKind::Bool,
            Self::I64(_) => WireObservationValueKind::I64,
            Self::U64(_) => WireObservationValueKind::U64,
            Self::F32Bits(_) => WireObservationValueKind::F32Bits,
            Self::F64Bits(_) => WireObservationValueKind::F64Bits,
            Self::Text(_) => WireObservationValueKind::Text,
            Self::EvidenceDigest(_) => WireObservationValueKind::EvidenceDigest,
        }
    }

    fn is_numeric(&self) -> bool {
        matches!(
            self,
            Self::I64(_) | Self::U64(_) | Self::F32Bits(_) | Self::F64Bits(_)
        )
    }

    fn is_finite(&self) -> bool {
        match self {
            Self::I64(_) | Self::U64(_) => true,
            Self::F32Bits(bits) => f32::from_bits(*bits).is_finite(),
            Self::F64Bits(bits) => f64::from_bits(*bits).is_finite(),
            Self::Bool(_) | Self::Text(_) | Self::EvidenceDigest(_) => false,
        }
    }

    fn is_positive(&self) -> bool {
        match self {
            Self::I64(value) => *value > 0,
            Self::U64(value) => *value > 0,
            Self::F32Bits(bits) => f32::from_bits(*bits) > 0.0,
            Self::F64Bits(bits) => f64::from_bits(*bits) > 0.0,
            Self::Bool(_) | Self::Text(_) | Self::EvidenceDigest(_) => false,
        }
    }

    pub(super) fn canonical_text(&self) -> String {
        match self {
            Self::Bool(value) => {
                if *value {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            Self::I64(value) => value.to_string(),
            Self::U64(value) | Self::F64Bits(value) => value.to_string(),
            Self::F32Bits(value) => value.to_string(),
            Self::Text(value) => value.clone(),
            Self::EvidenceDigest(value) => value.as_str().to_owned(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireRawObservation {
    pub(super) observation_id: String,
    pub(super) unit: WireObservationUnit,
    pub(super) value: WireObservationValue,
}

impl WireRawObservation {
    pub(super) fn from_observed(value: &ObservedObservation) -> Self {
        Self {
            observation_id: value.id().as_str().to_owned(),
            unit: value.unit().into(),
            value: WireObservationValue::from_value(value.value()),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        crate::ObservationId::parse(&self.observation_id)
            .map_err(|error| format!("invalid raw observation ID: {error}"))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireObservationRequirement {
    Required,
    Optional,
}

impl From<ObservationRequirement> for WireObservationRequirement {
    fn from(value: ObservationRequirement) -> Self {
        match value {
            ObservationRequirement::Required => Self::Required,
            ObservationRequirement::Optional => Self::Optional,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireObservationExpectation {
    Exact {
        expected: WireObservationValue,
    },
    WithinAbsolute {
        expected: WireObservationValue,
        tolerance: WireObservationValue,
    },
    AtLeast {
        minimum: WireObservationValue,
    },
    AtMost {
        maximum: WireObservationValue,
    },
    BetweenInclusive {
        minimum: WireObservationValue,
        maximum: WireObservationValue,
    },
    MatchesObservation {
        reference_observation_id: String,
    },
}

impl WireObservationExpectation {
    fn from_expectation(value: &ObservationExpectation) -> Self {
        match value {
            ObservationExpectation::Exact(expected) => Self::Exact {
                expected: WireObservationValue::from_value(expected),
            },
            ObservationExpectation::WithinAbsolute {
                expected,
                tolerance,
            } => Self::WithinAbsolute {
                expected: WireObservationValue::from_value(expected),
                tolerance: WireObservationValue::from_value(tolerance),
            },
            ObservationExpectation::AtLeast(minimum) => Self::AtLeast {
                minimum: WireObservationValue::from_value(minimum),
            },
            ObservationExpectation::AtMost(maximum) => Self::AtMost {
                maximum: WireObservationValue::from_value(maximum),
            },
            ObservationExpectation::BetweenInclusive { minimum, maximum } => {
                Self::BetweenInclusive {
                    minimum: WireObservationValue::from_value(minimum),
                    maximum: WireObservationValue::from_value(maximum),
                }
            }
            ObservationExpectation::MatchesObservation(reference_id) => Self::MatchesObservation {
                reference_observation_id: reference_id.as_str().to_owned(),
            },
        }
    }

    fn value_kind(&self) -> Option<WireObservationValueKind> {
        match self {
            Self::Exact { expected }
            | Self::WithinAbsolute { expected, .. }
            | Self::AtLeast { minimum: expected }
            | Self::AtMost { maximum: expected }
            | Self::BetweenInclusive {
                minimum: expected, ..
            } => Some(expected.kind()),
            Self::MatchesObservation { .. } => None,
        }
    }

    fn validate(&self, value_kind: WireObservationValueKind) -> Result<(), String> {
        match self {
            Self::WithinAbsolute {
                expected,
                tolerance,
            } if expected.kind() != tolerance.kind() => {
                return Err("absolute expectation mixes value kinds".to_owned());
            }
            Self::BetweenInclusive { minimum, maximum } if minimum.kind() != maximum.kind() => {
                return Err("inclusive expectation mixes value kinds".to_owned());
            }
            Self::MatchesObservation {
                reference_observation_id,
            } => {
                crate::ObservationId::parse(reference_observation_id)
                    .map_err(|error| format!("invalid reference observation ID: {error}"))?;
            }
            Self::Exact { .. }
            | Self::WithinAbsolute { .. }
            | Self::AtLeast { .. }
            | Self::AtMost { .. }
            | Self::BetweenInclusive { .. } => {}
        }
        if self
            .value_kind()
            .is_some_and(|expected| expected != value_kind)
        {
            return Err("expectation value kind does not match its contract".to_owned());
        }
        match self {
            Self::Exact { .. } | Self::MatchesObservation { .. } => {}
            Self::WithinAbsolute {
                expected,
                tolerance,
            } => {
                if !expected.is_numeric()
                    || !expected.is_finite()
                    || !tolerance.is_finite()
                    || !tolerance.is_positive()
                {
                    return Err(
                        "absolute expectation requires finite numeric values and positive tolerance"
                            .to_owned(),
                    );
                }
            }
            Self::AtLeast { minimum } | Self::AtMost { maximum: minimum } => {
                if !minimum.is_numeric() || !minimum.is_finite() {
                    return Err("ordered expectation requires a finite numeric bound".to_owned());
                }
            }
            Self::BetweenInclusive { minimum, maximum } => {
                if !minimum.is_numeric()
                    || !minimum.is_finite()
                    || !maximum.is_finite()
                    || !less_than_or_equal(minimum, maximum)
                {
                    return Err(
                        "inclusive expectation requires finite ordered numeric bounds".to_owned(),
                    );
                }
            }
        }
        Ok(())
    }

    fn matches_raw(
        &self,
        actual: &WireObservationValue,
        actual_unit: WireObservationUnit,
        raw: &[WireRawObservation],
    ) -> Result<bool, String> {
        Ok(match self {
            Self::Exact { expected } => actual == expected,
            Self::WithinAbsolute {
                expected,
                tolerance,
            } => within_absolute(actual, expected, tolerance),
            Self::AtLeast { minimum } => less_than_or_equal(minimum, actual),
            Self::AtMost { maximum } => less_than_or_equal(actual, maximum),
            Self::BetweenInclusive { minimum, maximum } => {
                less_than_or_equal(minimum, actual) && less_than_or_equal(actual, maximum)
            }
            Self::MatchesObservation {
                reference_observation_id,
            } => {
                let references = raw
                    .iter()
                    .filter(|candidate| candidate.observation_id == *reference_observation_id)
                    .collect::<Vec<_>>();
                let [reference] = references.as_slice() else {
                    return Err("relational observation lacks exactly one raw reference".to_owned());
                };
                if reference.unit != actual_unit || reference.value.kind() != actual.kind() {
                    return Err(
                        "relational observation reference has a different unit or value kind"
                            .to_owned(),
                    );
                }
                actual == &reference.value
            }
        })
    }

    fn matches_typed(
        &self,
        actual: &WireObservationValue,
        actual_unit: WireObservationUnit,
        observations: &[WireValidatedObservation],
    ) -> Result<bool, String> {
        if !matches!(self, Self::MatchesObservation { .. }) {
            return self.matches_raw(actual, actual_unit, &[]);
        }
        let Self::MatchesObservation {
            reference_observation_id,
        } = self
        else {
            unreachable!("non-relational expectation returned above");
        };
        let references = observations
            .iter()
            .filter(|candidate| candidate.contract.observation_id == *reference_observation_id)
            .collect::<Vec<_>>();
        let [reference] = references.as_slice() else {
            return Err("relational observation lacks exactly one typed reference".to_owned());
        };
        if reference.contract.unit != actual_unit || reference.actual.kind() != actual.kind() {
            return Err(
                "relational observation reference has a different unit or value kind".to_owned(),
            );
        }
        Ok(actual == &reference.actual)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireObservationVerdict {
    Match,
    Mismatch,
}

impl From<ObservationVerdict> for WireObservationVerdict {
    fn from(value: ObservationVerdict) -> Self {
        match value {
            ObservationVerdict::Match => Self::Match,
            ObservationVerdict::Mismatch => Self::Mismatch,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireValidatedObservation {
    pub(super) contract: WireObservationContract,
    pub(super) actual: WireObservationValue,
    pub(super) verdict: WireObservationVerdict,
}

impl WireValidatedObservation {
    pub(super) fn from_typed(value: &TypedObservation) -> Self {
        Self {
            contract: WireObservationContract::from_contract(value.contract()),
            actual: WireObservationValue::from_value(value.actual()),
            verdict: value.verdict().into(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        self.contract.validate()?;
        if self.actual.kind() != self.contract.value_kind {
            return Err("actual observation value kind does not match its contract".to_owned());
        }
        Ok(())
    }

    pub(super) fn validate_verdict(
        &self,
        raw_value: &WireRawObservation,
        raw_observations: &[WireRawObservation],
    ) -> Result<(), String> {
        if raw_value.observation_id != self.contract.observation_id
            || raw_value.unit != self.contract.unit
            || raw_value.value != self.actual
        {
            return Err("validated observation does not match its raw observation".to_owned());
        }
        let matches = self.contract.expectation.matches_raw(
            &self.actual,
            self.contract.unit,
            raw_observations,
        )?;
        let expected = if matches {
            WireObservationVerdict::Match
        } else {
            WireObservationVerdict::Mismatch
        };
        if self.verdict != expected {
            return Err("validated observation verdict does not match its contract".to_owned());
        }
        Ok(())
    }

    pub(super) fn validate_typed_verdict(
        &self,
        observations: &[WireValidatedObservation],
    ) -> Result<(), String> {
        let matches = self.contract.expectation.matches_typed(
            &self.actual,
            self.contract.unit,
            observations,
        )?;
        let expected = if matches {
            WireObservationVerdict::Match
        } else {
            WireObservationVerdict::Mismatch
        };
        if self.verdict != expected {
            return Err("typed observation verdict does not match its contract".to_owned());
        }
        Ok(())
    }
}

pub(super) fn validate_typed_observation_set(
    observations: &[WireValidatedObservation],
    artifacts: &[WireArtifact],
) -> Result<(), String> {
    for observation in observations {
        observation.validate()?;
        observation.contract.validate_authority_binding(artifacts)?;
    }
    if !observations
        .windows(2)
        .all(|pair| pair[0].contract.observation_id < pair[1].contract.observation_id)
    {
        return Err("typed observations must be strictly ordered and unique".to_owned());
    }
    let by_id = observations
        .iter()
        .map(|observation| (observation.contract.observation_id.as_str(), observation))
        .collect::<BTreeMap<_, _>>();
    for observation in observations {
        let WireObservationExpectation::MatchesObservation {
            reference_observation_id,
        } = &observation.contract.expectation
        else {
            continue;
        };
        let reference = by_id
            .get(reference_observation_id.as_str())
            .ok_or_else(|| {
                format!(
                    "relational observation `{}` references missing `{reference_observation_id}`",
                    observation.contract.observation_id
                )
            })?;
        if observation.contract.unit != reference.contract.unit
            || observation.contract.value_kind != reference.contract.value_kind
        {
            return Err(
                "relational observation contract has a different unit or value kind".to_owned(),
            );
        }
        if observation.contract.requirement == WireObservationRequirement::Required
            && reference.contract.requirement == WireObservationRequirement::Optional
        {
            return Err(
                "required relational observation references an optional observation".to_owned(),
            );
        }
    }
    validate_relational_cycles(&by_id)
}

fn validate_relational_cycles(
    observations: &BTreeMap<&str, &WireValidatedObservation>,
) -> Result<(), String> {
    let mut complete = BTreeSet::new();
    for start in observations.keys().copied() {
        if complete.contains(start) {
            continue;
        }
        let mut path = Vec::new();
        let mut positions = BTreeMap::new();
        let mut current = start;
        loop {
            if positions.insert(current, path.len()).is_some() {
                return Err("relational observation contracts contain a cycle".to_owned());
            }
            if complete.contains(current) {
                break;
            }
            path.push(current);
            let Some(WireObservationExpectation::MatchesObservation {
                reference_observation_id,
            }) = observations
                .get(current)
                .map(|observation| &observation.contract.expectation)
            else {
                break;
            };
            current = reference_observation_id;
        }
        complete.extend(path);
    }
    Ok(())
}
