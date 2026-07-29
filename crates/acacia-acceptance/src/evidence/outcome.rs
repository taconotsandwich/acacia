use std::{fmt, num::NonZeroUsize, path::PathBuf, time::Duration};

use acacia_validation::{EvidenceDigest, MutationOutcome, NegativeControlId};

use crate::{
    contract::ScenarioEvidenceAuthority, CapabilityExecutionDecision, CapabilityPreflightStatus,
    InstalledAdapterReport, ScenarioAdapter, ScenarioCapability, ScenarioExecutionId,
    ScenarioReviewStatus, ScenarioTeardownReport,
};

use super::{
    CapabilityDecisionEvidence, CapabilityDecisionEvidenceError, NegativeControlEvidence,
    ObservationVerdict, ScenarioArtifactSet, ScenarioFailure, ScenarioFailureCategory,
    ScenarioFailureConstructionError, ScenarioSkip, ScenarioTeardownEvidence,
    ScenarioTeardownEvidenceError, TypedObservation,
};

mod validation;

use validation::{
    adapter_contract_failures, canonicalize_observations, canonicalize_partial_observations,
    missing_negative_controls, reject_duplicate_adapters, reject_duplicate_capabilities,
    reject_duplicate_controls, reject_duplicate_skips, require_automated,
    require_exact_capability_inventory, require_review_status, validate_control_bindings,
};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ScenarioOutcome {
    Passed,
    Failed,
    Unavailable,
    Skipped,
    Disputed,
}

impl ScenarioOutcome {
    pub const ALL: [Self; 5] = [
        Self::Passed,
        Self::Failed,
        Self::Unavailable,
        Self::Skipped,
        Self::Disputed,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Unavailable => "unavailable",
            Self::Skipped => "skipped",
            Self::Disputed => "disputed",
        }
    }
}

impl fmt::Display for ScenarioOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug)]
pub(crate) struct CompletedScenarioEvidence {
    workspace_root: Option<PathBuf>,
    installed_adapters: Vec<InstalledAdapterReport>,
    capability_decision: CapabilityExecutionDecision,
    observations: Vec<TypedObservation>,
    artifacts: ScenarioArtifactSet,
    negative_controls: Vec<NegativeControlEvidence>,
    failures: Vec<ScenarioFailure>,
    skips: Vec<ScenarioSkip>,
    duration: Duration,
    teardown: ScenarioTeardownReport,
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct CompletedScenarioEvidenceTestInput {
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) installed_adapters: Vec<InstalledAdapterReport>,
    pub(crate) capability_decision: CapabilityExecutionDecision,
    pub(crate) observations: Vec<TypedObservation>,
    pub(crate) artifacts: ScenarioArtifactSet,
    pub(crate) negative_controls: Vec<NegativeControlEvidence>,
    pub(crate) failures: Vec<ScenarioFailure>,
    pub(crate) skips: Vec<ScenarioSkip>,
    pub(crate) duration: Duration,
    pub(crate) teardown: ScenarioTeardownReport,
}

#[cfg(test)]
impl CompletedScenarioEvidence {
    pub(crate) fn for_test(input: CompletedScenarioEvidenceTestInput) -> Self {
        Self {
            workspace_root: input.workspace_root,
            installed_adapters: input.installed_adapters,
            capability_decision: input.capability_decision,
            observations: input.observations,
            artifacts: input.artifacts,
            negative_controls: input.negative_controls,
            failures: input.failures,
            skips: input.skips,
            duration: input.duration,
            teardown: input.teardown,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioOutcomeEvidence {
    execution_id: ScenarioExecutionId,
    authority_digest: EvidenceDigest,
    installed_adapters: Vec<InstalledAdapterReport>,
    capability_decisions: Vec<CapabilityDecisionEvidence>,
    observations: Vec<TypedObservation>,
    artifacts: ScenarioArtifactSet,
    negative_controls: Vec<NegativeControlEvidence>,
    failures: Vec<ScenarioFailure>,
    skips: Vec<ScenarioSkip>,
    attempt: u32,
    duration: Duration,
    teardown: ScenarioTeardownEvidence,
    outcome: ScenarioOutcome,
}

impl ScenarioOutcomeEvidence {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the canonical NDJSON collector cutover consumes completed outcomes next"
        )
    )]
    pub(crate) fn completed(
        authority: &ScenarioEvidenceAuthority,
        mut evidence: CompletedScenarioEvidence,
    ) -> Result<Self, ScenarioOutcomeEvidenceError> {
        let metadata = authority.metadata();
        let policy = authority.policy();
        require_automated(metadata)?;
        require_review_status(authority.review_status(), ScenarioReviewStatus::Approved)?;
        evidence
            .installed_adapters
            .sort_by_key(InstalledAdapterReport::adapter);
        reject_duplicate_adapters(&evidence.installed_adapters)?;
        let capability_decisions = require_capability_decision(
            authority,
            &evidence.capability_decision,
            CapabilityPreflightStatus::Available,
        )?;
        reject_duplicate_skips(&evidence.skips)?;
        let canonical_observations = if evidence.skips.is_empty() {
            canonicalize_observations(policy, &evidence.observations, &evidence.artifacts)
        } else {
            canonicalize_partial_observations(policy, &evidence.observations, &evidence.artifacts)
        };
        evidence.observations = match canonical_observations {
            Ok(observations) => observations,
            Err(error) => {
                evidence.failures.push(
                    ScenarioFailure::from_observation_set_error(error)
                        .map_err(ScenarioOutcomeEvidenceError::InvalidDerivedFailure)?,
                );
                Vec::new()
            }
        };
        evidence
            .negative_controls
            .sort_by(|left, right| left.control_id().cmp(right.control_id()));
        reject_duplicate_controls(&evidence.negative_controls)?;
        validate_control_bindings(authority, &evidence.negative_controls)?;

        evidence.failures.extend(
            adapter_contract_failures(
                metadata,
                evidence.workspace_root.as_deref(),
                &evidence.installed_adapters,
            )
            .map_err(ScenarioOutcomeEvidenceError::InvalidDerivedFailure)?,
        );
        if evidence.skips.is_empty() {
            let missing_negative_controls =
                missing_negative_controls(policy, &evidence.negative_controls);
            if !missing_negative_controls.is_empty() {
                evidence.failures.push(
                    ScenarioFailure::evidence_inventory(Vec::new(), missing_negative_controls)
                        .map_err(ScenarioOutcomeEvidenceError::InvalidDerivedFailure)?,
                );
            }
        }
        let mismatched_observations = evidence
            .observations
            .iter()
            .filter(|observation| observation.verdict() == ObservationVerdict::Mismatch)
            .cloned()
            .collect::<Vec<_>>();
        for observation in mismatched_observations {
            evidence.failures.push(
                ScenarioFailure::observation_mismatch(observation)
                    .map_err(ScenarioOutcomeEvidenceError::InvalidDerivedFailure)?,
            );
        }
        for control in evidence
            .negative_controls
            .iter()
            .filter(|control| control.mutation().outcome() != MutationOutcome::Caught)
        {
            evidence.failures.push(
                ScenarioFailure::negative_control(
                    control.control_id().clone(),
                    control.mutation_id().clone(),
                    control.mutation().outcome(),
                )
                .map_err(ScenarioOutcomeEvidenceError::InvalidDerivedFailure)?,
            );
        }
        let teardown = ScenarioTeardownEvidence::completed(&evidence.teardown);
        for failure in evidence.teardown.failures() {
            evidence.failures.push(
                ScenarioFailure::teardown(failure.clone())
                    .map_err(ScenarioOutcomeEvidenceError::InvalidDerivedFailure)?,
            );
        }
        let failed = !evidence.failures.is_empty() || !teardown.is_success();
        let outcome = if failed {
            ScenarioOutcome::Failed
        } else if !evidence.skips.is_empty() {
            ScenarioOutcome::Skipped
        } else {
            ScenarioOutcome::Passed
        };

        Ok(Self {
            execution_id: authority.execution_id().clone(),
            authority_digest: authority.digest().clone(),
            installed_adapters: evidence.installed_adapters,
            capability_decisions,
            observations: evidence.observations,
            artifacts: evidence.artifacts,
            negative_controls: evidence.negative_controls,
            failures: evidence.failures,
            skips: evidence.skips,
            attempt: 1,
            duration: evidence.duration,
            teardown,
            outcome,
        })
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the canonical NDJSON collector cutover emits unavailable outcomes next"
        )
    )]
    pub(crate) fn capability_unavailable(
        authority: &ScenarioEvidenceAuthority,
        decision: &CapabilityExecutionDecision,
    ) -> Result<Self, ScenarioOutcomeEvidenceError> {
        require_capability_terminal(
            authority,
            decision,
            CapabilityPreflightStatus::Unavailable,
            ScenarioOutcome::Unavailable,
        )
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the canonical NDJSON collector cutover emits failed preflights next"
        )
    )]
    pub(crate) fn capability_failed(
        authority: &ScenarioEvidenceAuthority,
        decision: &CapabilityExecutionDecision,
    ) -> Result<Self, ScenarioOutcomeEvidenceError> {
        require_capability_terminal(
            authority,
            decision,
            CapabilityPreflightStatus::Failed,
            ScenarioOutcome::Failed,
        )
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the canonical NDJSON collector cutover emits disputed outcomes next"
        )
    )]
    pub(crate) fn disputed(
        authority: &ScenarioEvidenceAuthority,
    ) -> Result<Self, ScenarioOutcomeEvidenceError> {
        require_automated(authority.metadata())?;
        require_review_status(authority.review_status(), ScenarioReviewStatus::Disputed)?;
        Ok(Self::not_started(
            authority,
            Vec::new(),
            Vec::new(),
            ScenarioTeardownEvidence::disputed(),
            ScenarioOutcome::Disputed,
        ))
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the canonical NDJSON collector cutover emits harness failures next"
        )
    )]
    pub(crate) fn harness_failed(
        authority: &ScenarioEvidenceAuthority,
        decision: &CapabilityExecutionDecision,
        failure: ScenarioFailure,
    ) -> Result<Self, ScenarioOutcomeEvidenceError> {
        require_automated(authority.metadata())?;
        require_review_status(authority.review_status(), ScenarioReviewStatus::Approved)?;
        if failure.category() != ScenarioFailureCategory::HarnessContract {
            return Err(ScenarioOutcomeEvidenceError::NonHarnessFailure(
                failure.category(),
            ));
        }
        let decisions =
            require_capability_decision(authority, decision, CapabilityPreflightStatus::Available)?;
        let teardown = ScenarioTeardownEvidence::harness_failed(decisions.clone())
            .map_err(ScenarioOutcomeEvidenceError::InvalidCapabilityTerminal)?;
        Ok(Self::not_started(
            authority,
            decisions,
            vec![failure],
            teardown,
            ScenarioOutcome::Failed,
        ))
    }

    fn not_started(
        authority: &ScenarioEvidenceAuthority,
        capability_decisions: Vec<CapabilityDecisionEvidence>,
        failures: Vec<ScenarioFailure>,
        teardown: ScenarioTeardownEvidence,
        outcome: ScenarioOutcome,
    ) -> Self {
        Self {
            execution_id: authority.execution_id().clone(),
            authority_digest: authority.digest().clone(),
            installed_adapters: Vec::new(),
            capability_decisions,
            observations: Vec::new(),
            artifacts: ScenarioArtifactSet::default(),
            negative_controls: Vec::new(),
            failures,
            skips: Vec::new(),
            attempt: 0,
            duration: Duration::ZERO,
            teardown,
            outcome,
        }
    }

    #[must_use]
    pub const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub const fn authority_digest(&self) -> &EvidenceDigest {
        &self.authority_digest
    }

    #[must_use]
    pub fn installed_adapters(&self) -> &[InstalledAdapterReport] {
        &self.installed_adapters
    }

    #[must_use]
    pub fn capability_decisions(&self) -> &[CapabilityDecisionEvidence] {
        &self.capability_decisions
    }

    #[must_use]
    pub fn observations(&self) -> &[TypedObservation] {
        &self.observations
    }

    #[must_use]
    pub const fn artifacts(&self) -> &ScenarioArtifactSet {
        &self.artifacts
    }

    #[must_use]
    pub fn negative_controls(&self) -> &[NegativeControlEvidence] {
        &self.negative_controls
    }

    #[must_use]
    pub fn failures(&self) -> &[ScenarioFailure] {
        &self.failures
    }

    #[must_use]
    pub fn skips(&self) -> &[ScenarioSkip] {
        &self.skips
    }

    #[must_use]
    pub const fn attempt(&self) -> u32 {
        self.attempt
    }

    #[must_use]
    pub const fn duration(&self) -> Duration {
        self.duration
    }

    #[must_use]
    pub const fn teardown(&self) -> &ScenarioTeardownEvidence {
        &self.teardown
    }

    #[must_use]
    pub const fn outcome(&self) -> ScenarioOutcome {
        self.outcome
    }
}

fn require_capability_terminal(
    authority: &ScenarioEvidenceAuthority,
    decision: &CapabilityExecutionDecision,
    expected_status: CapabilityPreflightStatus,
    outcome: ScenarioOutcome,
) -> Result<ScenarioOutcomeEvidence, ScenarioOutcomeEvidenceError> {
    require_automated(authority.metadata())?;
    require_review_status(authority.review_status(), ScenarioReviewStatus::Approved)?;
    let decisions = require_capability_decision(authority, decision, expected_status)?;
    let teardown = match expected_status {
        CapabilityPreflightStatus::Unavailable => {
            ScenarioTeardownEvidence::capability_unavailable(decisions.clone())
        }
        CapabilityPreflightStatus::Failed => {
            ScenarioTeardownEvidence::capability_failed(decisions.clone())
        }
        CapabilityPreflightStatus::Available => {
            unreachable!("available capability decisions are not terminal")
        }
    }
    .map_err(ScenarioOutcomeEvidenceError::InvalidCapabilityTerminal)?;
    Ok(ScenarioOutcomeEvidence::not_started(
        authority,
        decisions,
        Vec::new(),
        teardown,
        outcome,
    ))
}

fn require_capability_decision(
    authority: &ScenarioEvidenceAuthority,
    decision: &CapabilityExecutionDecision,
    expected_status: CapabilityPreflightStatus,
) -> Result<Vec<CapabilityDecisionEvidence>, ScenarioOutcomeEvidenceError> {
    if decision.execution_id() != authority.execution_id() {
        return Err(
            ScenarioOutcomeEvidenceError::CapabilityExecutionIdentityMismatch {
                expected: authority.execution_id().clone(),
                actual: decision.execution_id().clone(),
            },
        );
    }
    if decision.status() != expected_status {
        return Err(ScenarioOutcomeEvidenceError::CapabilityStatusMismatch {
            expected: expected_status,
            actual: decision.status(),
        });
    }
    let mut decisions = decision
        .outcomes()
        .iter()
        .map(CapabilityDecisionEvidence::try_from_preflight)
        .collect::<Result<Vec<_>, _>>()
        .map_err(ScenarioOutcomeEvidenceError::InvalidCapabilityDecision)?;
    decisions.sort_by_key(|evidence| evidence.requirement().capability);
    reject_duplicate_capabilities(&decisions)?;
    require_exact_capability_inventory(authority.metadata(), &decisions)?;
    Ok(decisions)
}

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
    NonHarnessFailure(ScenarioFailureCategory),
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
            Self::NonHarnessFailure(category) => write!(
                formatter,
                "not-started harness failure requires `harness-contract`, not `{}`",
                category.as_str()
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
            | Self::NonHarnessFailure(_)
            | Self::InvalidCapabilityInventory { .. }
            | Self::CapabilityExecutionIdentityMismatch { .. }
            | Self::CapabilityStatusMismatch { .. } => None,
        }
    }
}
