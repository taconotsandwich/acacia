use std::fmt;

use super::{
    ExpectedValueAuthority, ObservationId, ObservationUnit, ObservationValue, ObservationValueKind,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationRequirement {
    Required,
    Optional,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationExpectation {
    Exact(ObservationValue),
    WithinAbsolute {
        expected: ObservationValue,
        tolerance: ObservationValue,
    },
    AtLeast(ObservationValue),
    AtMost(ObservationValue),
    BetweenInclusive {
        minimum: ObservationValue,
        maximum: ObservationValue,
    },
    MatchesObservation(ObservationId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationContract {
    id: ObservationId,
    requirement: ObservationRequirement,
    unit: ObservationUnit,
    value_kind: ObservationValueKind,
    expectation: ObservationExpectation,
    authority: Option<ExpectedValueAuthority>,
}

impl ObservationContract {
    pub fn new(
        id: ObservationId,
        requirement: ObservationRequirement,
        unit: ObservationUnit,
        expectation: ObservationExpectation,
        authority: ExpectedValueAuthority,
    ) -> Result<Self, ObservationContractError> {
        if matches!(&expectation, ObservationExpectation::MatchesObservation(_)) {
            return Err(
                ObservationContractError::RelationalExpectationRequiresDedicatedConstructor,
            );
        }
        let kind = expectation.validated_kind()?;
        if !unit.accepts(kind) {
            return Err(ObservationContractError::UnitKindMismatch { unit, kind });
        }
        Ok(Self {
            id,
            requirement,
            unit,
            value_kind: kind,
            expectation,
            authority: Some(authority),
        })
    }

    pub fn matches_observation(
        id: ObservationId,
        requirement: ObservationRequirement,
        unit: ObservationUnit,
        value_kind: ObservationValueKind,
        reference_id: ObservationId,
    ) -> Result<Self, ObservationContractError> {
        if id == reference_id {
            return Err(ObservationContractError::SelfReferentialRelation);
        }
        if !unit.accepts(value_kind) {
            return Err(ObservationContractError::UnitKindMismatch {
                unit,
                kind: value_kind,
            });
        }
        Ok(Self {
            id,
            requirement,
            unit,
            value_kind,
            expectation: ObservationExpectation::MatchesObservation(reference_id),
            authority: None,
        })
    }

    #[must_use]
    pub const fn id(&self) -> &ObservationId {
        &self.id
    }

    #[must_use]
    pub const fn requirement(&self) -> ObservationRequirement {
        self.requirement
    }

    #[must_use]
    pub const fn unit(&self) -> ObservationUnit {
        self.unit
    }

    #[must_use]
    pub const fn value_kind(&self) -> ObservationValueKind {
        self.value_kind
    }

    #[must_use]
    pub const fn expectation(&self) -> &ObservationExpectation {
        &self.expectation
    }

    #[must_use]
    pub const fn authority(&self) -> Option<&ExpectedValueAuthority> {
        self.authority.as_ref()
    }

    #[must_use]
    pub const fn referenced_observation_id(&self) -> Option<&ObservationId> {
        match &self.expectation {
            ObservationExpectation::MatchesObservation(reference_id) => Some(reference_id),
            ObservationExpectation::Exact(_)
            | ObservationExpectation::WithinAbsolute { .. }
            | ObservationExpectation::AtLeast(_)
            | ObservationExpectation::AtMost(_)
            | ObservationExpectation::BetweenInclusive { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObservationContractError {
    MixedValueKinds {
        expected: ObservationValueKind,
        actual: ObservationValueKind,
    },
    NonNumericExpectation(ObservationValueKind),
    UnitKindMismatch {
        unit: ObservationUnit,
        kind: ObservationValueKind,
    },
    NonFiniteBound,
    NonFiniteTolerance,
    NonPositiveTolerance,
    InvalidInclusiveRange,
    RelationalExpectationRequiresDedicatedConstructor,
    SelfReferentialRelation,
}

impl fmt::Display for ObservationContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MixedValueKinds { expected, actual } => write!(
                formatter,
                "observation expectation mixes {} and {} values",
                expected.as_str(),
                actual.as_str()
            ),
            Self::NonNumericExpectation(kind) => write!(
                formatter,
                "{} observations do not support ordered or tolerance expectations",
                kind.as_str()
            ),
            Self::UnitKindMismatch { unit, kind } => write!(
                formatter,
                "observation unit `{}` cannot describe a {} value",
                unit.as_str(),
                kind.as_str()
            ),
            Self::NonFiniteBound => {
                formatter.write_str("ordered observation bounds must be finite")
            }
            Self::NonFiniteTolerance => {
                formatter.write_str("absolute observation tolerance must be finite")
            }
            Self::NonPositiveTolerance => {
                formatter.write_str("absolute observation tolerance must be positive")
            }
            Self::InvalidInclusiveRange => {
                formatter.write_str("inclusive observation minimum exceeds its maximum")
            }
            Self::RelationalExpectationRequiresDedicatedConstructor => formatter.write_str(
                "relational observations require ObservationContract::matches_observation",
            ),
            Self::SelfReferentialRelation => {
                formatter.write_str("an observation cannot match itself as a relation")
            }
        }
    }
}

impl std::error::Error for ObservationContractError {}
