use std::{fmt, path::PathBuf, time::Duration};

use acacia_validation::{EvidenceDigest, MutationOutcome};

use crate::scenario::ScenarioCompletionDraft;
use crate::{
    CapabilityExecutionDecision, CapabilityPreflightStatus, InstalledAdapterReport,
    ScenarioExecutionId, ScenarioReviewStatus, ScenarioTeardownReport,
    contract::ScenarioEvidenceAuthority,
};

use super::{
    CapabilityDecisionEvidence, NegativeControlEvidence, ObservationVerdict, ScenarioArtifactSet,
    ScenarioFailure, ScenarioFailureCategory, ScenarioSkip, ScenarioTeardownEvidence,
    TypedObservation,
};

mod error;
mod record;
mod validation;

pub use error::ScenarioOutcomeEvidenceError;
pub(crate) use record::ScenarioOutcomeRecord;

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
    observations: Vec<super::ObservedObservation>,
    artifacts: ScenarioArtifactSet,
    negative_controls: Vec<NegativeControlEvidence>,
    failures: Vec<ScenarioFailure>,
    skips: Vec<ScenarioSkip>,
    duration: Duration,
    teardown: ScenarioTeardownReport,
}

impl CompletedScenarioEvidence {
    pub(crate) fn from_completion(
        draft: ScenarioCompletionDraft,
        event_failures: Vec<ScenarioFailure>,
        skips: Vec<ScenarioSkip>,
        teardown: ScenarioTeardownReport,
    ) -> Self {
        let ScenarioCompletionDraft {
            workspace_root,
            installed_adapters,
            capability_decision,
            observations,
            artifacts,
            negative_controls,
            mut failures,
            skips: mut recorded_skips,
            duration,
        } = draft;
        failures.extend(event_failures);
        recorded_skips.extend(skips);
        Self {
            workspace_root,
            installed_adapters,
            capability_decision,
            observations,
            artifacts,
            negative_controls,
            failures,
            skips: recorded_skips,
            duration,
            teardown,
        }
    }
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct CompletedScenarioEvidenceTestInput {
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) installed_adapters: Vec<InstalledAdapterReport>,
    pub(crate) capability_decision: CapabilityExecutionDecision,
    pub(crate) observations: Vec<super::ObservedObservation>,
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

#[derive(Debug, Eq, PartialEq)]
pub struct ScenarioOutcomeEvidence {
    execution_id: ScenarioExecutionId,
    authority_digest: EvidenceDigest,
    installed_adapters: Vec<InstalledAdapterReport>,
    capability_decisions: Vec<CapabilityDecisionEvidence>,
    raw_observations: Vec<super::ObservedObservation>,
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
        let observations = match canonical_observations {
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
        let mismatched_observations = observations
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
            raw_observations: evidence.observations,
            observations,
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

    pub(crate) fn harness_failed(
        authority: &ScenarioEvidenceAuthority,
        decision: &CapabilityExecutionDecision,
        failures: Vec<ScenarioFailure>,
    ) -> Result<Self, ScenarioOutcomeEvidenceError> {
        require_automated(authority.metadata())?;
        require_review_status(authority.review_status(), ScenarioReviewStatus::Approved)?;
        if !failures
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::HarnessContract)
        {
            return Err(ScenarioOutcomeEvidenceError::MissingHarnessContract);
        }
        let decisions =
            require_capability_decision(authority, decision, CapabilityPreflightStatus::Available)?;
        let teardown = ScenarioTeardownEvidence::harness_failed(decisions.clone())
            .map_err(ScenarioOutcomeEvidenceError::InvalidCapabilityTerminal)?;
        Ok(Self::not_started(
            authority,
            decisions,
            failures,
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
            raw_observations: Vec::new(),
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
    pub fn raw_observations(&self) -> &[super::ObservedObservation] {
        &self.raw_observations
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

    pub(crate) fn into_record(self) -> ScenarioOutcomeRecord {
        ScenarioOutcomeRecord::from_evidence(self)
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
