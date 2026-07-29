use std::{fmt, num::NonZeroUsize};

use acacia_validation::NegativeControlId;

use crate::{
    CapabilityDecisionEvidenceError, CapabilityPreflightStatus, ScenarioAdapter,
    ScenarioCapability, ScenarioExecutionId, ScenarioFailureConstructionError,
    ScenarioReviewStatus, ScenarioTeardownEvidenceError,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScenarioOutcomeEvidenceError {
    ManualScenario,
    ReviewStatusMismatch {
        expected: ScenarioReviewStatus,
        actual: ScenarioReviewStatus,
    },
    DuplicateAdapter(ScenarioAdapter),
    DuplicateCapability(ScenarioCapability),
    DuplicateNegativeControl(NegativeControlId),
    DuplicateSkip {
        source_line: NonZeroUsize,
        text: String,
    },
    NegativeControlBindingMismatch(NegativeControlId),
    MissingHarnessContract,
    InvalidCapabilityInventory {
        missing: Vec<ScenarioCapability>,
        unexpected: Vec<ScenarioCapability>,
    },
    CapabilityExecutionIdentityMismatch {
        expected: ScenarioExecutionId,
        actual: ScenarioExecutionId,
    },
    CapabilityStatusMismatch {
        expected: CapabilityPreflightStatus,
        actual: CapabilityPreflightStatus,
    },
    InvalidCapabilityDecision(CapabilityDecisionEvidenceError),
    InvalidCapabilityTerminal(ScenarioTeardownEvidenceError),
    InvalidDerivedFailure(ScenarioFailureConstructionError),
}

impl fmt::Display for ScenarioOutcomeEvidenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ManualScenario => formatter
                .write_str("automated scenario evidence cannot represent a manual scenario"),
            Self::ReviewStatusMismatch { expected, actual } => write!(
                formatter,
                "scenario terminal requires `{}` review status, not `{}`",
                expected.as_str(),
                actual.as_str()
            ),
            Self::DuplicateAdapter(adapter) => write!(
                formatter,
                "scenario evidence repeats installed adapter `{}`",
                adapter.as_str()
            ),
            Self::DuplicateCapability(capability) => write!(
                formatter,
                "scenario evidence repeats capability `{}`",
                capability.as_str()
            ),
            Self::DuplicateNegativeControl(control_id) => write!(
                formatter,
                "scenario evidence repeats negative control `{control_id}`"
            ),
            Self::DuplicateSkip { source_line, text } => write!(
                formatter,
                "scenario evidence repeats skipped step `{text}` at line {source_line}"
            ),
            Self::NegativeControlBindingMismatch(control_id) => write!(
                formatter,
                "scenario negative control `{control_id}` does not match its catalog binding"
            ),
            Self::MissingHarnessContract => formatter.write_str(
                "not-started harness failure requires a structured harness-contract failure",
            ),
            Self::InvalidCapabilityInventory {
                missing,
                unexpected,
            } => write!(
                formatter,
                "scenario capability evidence does not exactly match reviewed metadata; \
                 missing={missing:?}, unexpected={unexpected:?}"
            ),
            Self::CapabilityExecutionIdentityMismatch { expected, actual } => write!(
                formatter,
                "capability terminal for `{actual}` cannot satisfy execution `{expected}`"
            ),
            Self::CapabilityStatusMismatch { expected, actual } => write!(
                formatter,
                "capability terminal requires `{expected:?}` status, not `{actual:?}`"
            ),
            Self::InvalidCapabilityDecision(error) => error.fmt(formatter),
            Self::InvalidCapabilityTerminal(error) => error.fmt(formatter),
            Self::InvalidDerivedFailure(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ScenarioOutcomeEvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidCapabilityDecision(error) => Some(error),
            Self::InvalidCapabilityTerminal(error) => Some(error),
            Self::InvalidDerivedFailure(error) => Some(error),
            Self::ManualScenario
            | Self::ReviewStatusMismatch { .. }
            | Self::DuplicateAdapter(_)
            | Self::DuplicateCapability(_)
            | Self::DuplicateNegativeControl(_)
            | Self::DuplicateSkip { .. }
            | Self::NegativeControlBindingMismatch(_)
            | Self::MissingHarnessContract
            | Self::InvalidCapabilityInventory { .. }
            | Self::CapabilityExecutionIdentityMismatch { .. }
            | Self::CapabilityStatusMismatch { .. } => None,
        }
    }
}
