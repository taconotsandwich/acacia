use std::{collections::BTreeSet, fmt};

use crate::{
    CapabilityPreflightOutcome, CapabilityPreflightReason, CapabilityPreflightStatus,
    CapabilityProbeFacts, CapabilityProbeLease, RunnerCapability, ScenarioCapability,
    ScenarioTeardownFailure, ScenarioTeardownPhaseReport, ScenarioTeardownReport,
    contract::runner_capability,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CapabilityDecision {
    Available {
        probe_id: String,
        facts: CapabilityProbeFacts,
    },
    Unavailable {
        reason: CapabilityPreflightReason,
    },
    Failed {
        reason: CapabilityPreflightReason,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityDecisionEvidence {
    requirement: RunnerCapability,
    decision: CapabilityDecision,
}

impl CapabilityDecisionEvidence {
    pub fn try_from_preflight(
        outcome: &CapabilityPreflightOutcome,
    ) -> Result<Self, CapabilityDecisionEvidenceError> {
        let evidence = match outcome {
            CapabilityPreflightOutcome::Available { requirement, probe } => Self {
                requirement: validate_available_probe(*requirement, probe)?,
                decision: CapabilityDecision::Available {
                    probe_id: probe.probe_id().to_owned(),
                    facts: probe.facts().clone(),
                },
            },
            CapabilityPreflightOutcome::Unavailable {
                requirement,
                reason,
            } => Self {
                requirement: validate_requirement(*requirement)?,
                decision: CapabilityDecision::Unavailable {
                    reason: validate_preflight_reason(
                        *requirement,
                        CapabilityPreflightStatus::Unavailable,
                        reason,
                    )?,
                },
            },
            CapabilityPreflightOutcome::Failed {
                requirement,
                reason,
            } => Self {
                requirement: validate_requirement(*requirement)?,
                decision: CapabilityDecision::Failed {
                    reason: validate_preflight_reason(
                        *requirement,
                        CapabilityPreflightStatus::Failed,
                        reason,
                    )?,
                },
            },
        };
        Ok(evidence)
    }

    #[must_use]
    pub const fn requirement(&self) -> RunnerCapability {
        self.requirement
    }

    #[must_use]
    pub const fn status(&self) -> CapabilityPreflightStatus {
        match &self.decision {
            CapabilityDecision::Available { .. } => CapabilityPreflightStatus::Available,
            CapabilityDecision::Unavailable { .. } => CapabilityPreflightStatus::Unavailable,
            CapabilityDecision::Failed { .. } => CapabilityPreflightStatus::Failed,
        }
    }

    #[must_use]
    pub const fn decision(&self) -> &CapabilityDecision {
        &self.decision
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityDecisionEvidenceError {
    NonCanonicalRequirement,
    RequirementProbeCapabilityMismatch,
    ReasonStatusMismatch,
    DeclarationBindingMismatch,
    EmptyProbeIssue,
}

impl fmt::Display for CapabilityDecisionEvidenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::NonCanonicalRequirement => {
                "capability requirement does not match the canonical runner mapping"
            }
            Self::RequirementProbeCapabilityMismatch => {
                "available capability probe does not match its requirement"
            }
            Self::ReasonStatusMismatch => {
                "capability preflight reason does not match its terminal status"
            }
            Self::DeclarationBindingMismatch => {
                "capability declaration reason does not match its requirement"
            }
            Self::EmptyProbeIssue => "capability probe issue ID and reason must not be empty",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for CapabilityDecisionEvidenceError {}

fn validate_available_probe(
    requirement: RunnerCapability,
    probe: &CapabilityProbeLease,
) -> Result<RunnerCapability, CapabilityDecisionEvidenceError> {
    let requirement = validate_requirement(requirement)?;
    if probe.capability() != requirement.capability
        || probe.facts().capability() != requirement.capability
    {
        return Err(CapabilityDecisionEvidenceError::RequirementProbeCapabilityMismatch);
    }
    if probe.probe_id().trim().is_empty() {
        return Err(CapabilityDecisionEvidenceError::EmptyProbeIssue);
    }
    Ok(requirement)
}

fn validate_requirement(
    requirement: RunnerCapability,
) -> Result<RunnerCapability, CapabilityDecisionEvidenceError> {
    if requirement != runner_capability(requirement.capability) {
        return Err(CapabilityDecisionEvidenceError::NonCanonicalRequirement);
    }
    Ok(requirement)
}

fn validate_preflight_reason(
    requirement: RunnerCapability,
    status: CapabilityPreflightStatus,
    reason: &CapabilityPreflightReason,
) -> Result<CapabilityPreflightReason, CapabilityDecisionEvidenceError> {
    let allowed = matches!(
        (status, reason),
        (
            CapabilityPreflightStatus::Unavailable,
            CapabilityPreflightReason::RunnerDeclarationMissing { .. }
                | CapabilityPreflightReason::ProbeUnavailable { .. }
                | CapabilityPreflightReason::InsufficientGuarantee { .. }
        ) | (
            CapabilityPreflightStatus::Failed,
            CapabilityPreflightReason::RunnerDeclarationMalformed { .. }
                | CapabilityPreflightReason::RunnerDeclarationNotUnicode { .. }
                | CapabilityPreflightReason::ProbeResultMissing
                | CapabilityPreflightReason::ProbeFailed { .. }
        )
    );
    if !allowed {
        return Err(CapabilityDecisionEvidenceError::ReasonStatusMismatch);
    }
    match reason {
        CapabilityPreflightReason::RunnerDeclarationMissing {
            environment_variable,
            required_value,
        }
        | CapabilityPreflightReason::RunnerDeclarationNotUnicode {
            environment_variable,
            required_value,
        } => {
            if *environment_variable != requirement.environment_variable
                || *required_value != requirement.required_value
            {
                return Err(CapabilityDecisionEvidenceError::DeclarationBindingMismatch);
            }
        }
        CapabilityPreflightReason::RunnerDeclarationMalformed {
            environment_variable,
            required_value,
            actual_value,
        } => {
            if *environment_variable != requirement.environment_variable
                || *required_value != requirement.required_value
                || actual_value == requirement.required_value
            {
                return Err(CapabilityDecisionEvidenceError::DeclarationBindingMismatch);
            }
        }
        CapabilityPreflightReason::ProbeUnavailable { probe_id, reason }
        | CapabilityPreflightReason::ProbeFailed { probe_id, reason } => {
            if probe_id.trim().is_empty() || reason.trim().is_empty() {
                return Err(CapabilityDecisionEvidenceError::EmptyProbeIssue);
            }
        }
        CapabilityPreflightReason::InsufficientGuarantee { probe_id, facts } => {
            if requirement.capability != ScenarioCapability::CompleteDescendantContainment
                || probe_id.trim().is_empty()
                || facts.validate().is_err()
                || facts.observed().is_some()
            {
                return Err(CapabilityDecisionEvidenceError::EmptyProbeIssue);
            }
        }
        CapabilityPreflightReason::ProbeResultMissing => {}
    }
    Ok(reason.clone())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScenarioTeardownEvidence {
    Completed(ScenarioTeardownReport),
    NotStarted(ScenarioTeardownNotStarted),
}

impl ScenarioTeardownEvidence {
    #[must_use]
    pub fn completed(report: &ScenarioTeardownReport) -> Self {
        Self::Completed(report.clone())
    }

    pub fn capability_unavailable(
        mut decisions: Vec<CapabilityDecisionEvidence>,
    ) -> Result<Self, ScenarioTeardownEvidenceError> {
        validate_unique_capabilities(&decisions)?;
        if decisions.is_empty()
            || decisions.iter().any(|decision| {
                !matches!(
                    decision.status(),
                    CapabilityPreflightStatus::Available | CapabilityPreflightStatus::Unavailable
                )
            })
            || !decisions
                .iter()
                .any(|decision| decision.status() == CapabilityPreflightStatus::Unavailable)
        {
            return Err(ScenarioTeardownEvidenceError::InvalidCapabilityTerminal);
        }
        decisions.sort_by_key(|decision| decision.requirement().capability);
        Ok(Self::NotStarted(ScenarioTeardownNotStarted {
            kind: ScenarioTeardownNotStartedKind::CapabilityUnavailable,
            capability_decisions: decisions,
        }))
    }

    pub fn capability_failed(
        mut decisions: Vec<CapabilityDecisionEvidence>,
    ) -> Result<Self, ScenarioTeardownEvidenceError> {
        validate_unique_capabilities(&decisions)?;
        if decisions.is_empty()
            || !decisions
                .iter()
                .any(|decision| decision.status() == CapabilityPreflightStatus::Failed)
        {
            return Err(ScenarioTeardownEvidenceError::InvalidCapabilityTerminal);
        }
        decisions.sort_by_key(|decision| decision.requirement().capability);
        Ok(Self::NotStarted(ScenarioTeardownNotStarted {
            kind: ScenarioTeardownNotStartedKind::CapabilityFailed,
            capability_decisions: decisions,
        }))
    }

    pub fn harness_failed(
        mut decisions: Vec<CapabilityDecisionEvidence>,
    ) -> Result<Self, ScenarioTeardownEvidenceError> {
        validate_unique_capabilities(&decisions)?;
        if decisions
            .iter()
            .any(|decision| decision.status() != CapabilityPreflightStatus::Available)
        {
            return Err(ScenarioTeardownEvidenceError::InvalidCapabilityTerminal);
        }
        decisions.sort_by_key(|decision| decision.requirement().capability);
        Ok(Self::NotStarted(ScenarioTeardownNotStarted {
            kind: ScenarioTeardownNotStartedKind::HarnessFailed,
            capability_decisions: decisions,
        }))
    }

    #[must_use]
    pub fn disputed() -> Self {
        Self::NotStarted(ScenarioTeardownNotStarted {
            kind: ScenarioTeardownNotStartedKind::Disputed,
            capability_decisions: Vec::new(),
        })
    }

    #[must_use]
    pub fn manual() -> Self {
        Self::NotStarted(ScenarioTeardownNotStarted {
            kind: ScenarioTeardownNotStartedKind::Manual,
            capability_decisions: Vec::new(),
        })
    }

    #[must_use]
    pub fn completed_report(&self) -> Option<&ScenarioTeardownReport> {
        match self {
            Self::Completed(report) => Some(report),
            Self::NotStarted(_) => None,
        }
    }

    pub fn failures(&self) -> impl Iterator<Item = &ScenarioTeardownFailure> {
        self.completed_report()
            .into_iter()
            .flat_map(|report| report.failures())
    }

    #[must_use]
    pub fn phases(&self) -> &[ScenarioTeardownPhaseReport] {
        self.completed_report()
            .map_or(&[], ScenarioTeardownReport::phases)
    }

    #[must_use]
    pub fn is_success(&self) -> bool {
        self.completed_report()
            .is_some_and(ScenarioTeardownReport::is_success)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioTeardownNotStartedKind {
    CapabilityUnavailable,
    CapabilityFailed,
    HarnessFailed,
    Disputed,
    Manual,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTeardownNotStarted {
    kind: ScenarioTeardownNotStartedKind,
    capability_decisions: Vec<CapabilityDecisionEvidence>,
}

impl ScenarioTeardownNotStarted {
    #[must_use]
    pub const fn kind(&self) -> ScenarioTeardownNotStartedKind {
        self.kind
    }

    #[must_use]
    pub fn capability_decisions(&self) -> &[CapabilityDecisionEvidence] {
        &self.capability_decisions
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioTeardownEvidenceError {
    InvalidCapabilityTerminal,
    DuplicateCapability(crate::ScenarioCapability),
}

impl std::fmt::Display for ScenarioTeardownEvidenceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCapabilityTerminal => formatter.write_str(
                "teardown terminal capability decisions do not match the requested outcome",
            ),
            Self::DuplicateCapability(capability) => write!(
                formatter,
                "teardown terminal repeats capability `{}`",
                capability.as_str()
            ),
        }
    }
}

impl std::error::Error for ScenarioTeardownEvidenceError {}

fn validate_unique_capabilities(
    decisions: &[CapabilityDecisionEvidence],
) -> Result<(), ScenarioTeardownEvidenceError> {
    let mut capabilities = BTreeSet::new();
    for decision in decisions {
        let capability = decision.requirement().capability;
        if !capabilities.insert(capability) {
            return Err(ScenarioTeardownEvidenceError::DuplicateCapability(
                capability,
            ));
        }
    }
    Ok(())
}

pub(super) fn is_canonical_evidence_id(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split(['.', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}
