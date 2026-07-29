use std::time::Duration;

use acacia_validation::EvidenceDigest;

use crate::{InstalledAdapterReport, ScenarioExecutionId};

use super::{
    NegativeControlEvidence, ScenarioArtifactSet, ScenarioFailure, ScenarioOutcome,
    ScenarioOutcomeEvidence, ScenarioSkip, ScenarioTeardownEvidence, TypedObservation,
};
use crate::evidence::{CapabilityDecisionEvidence, ObservedObservation};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScenarioOutcomeRecord {
    execution_id: ScenarioExecutionId,
    authority_digest: EvidenceDigest,
    installed_adapters: Vec<InstalledAdapterReport>,
    capability_decisions: Vec<CapabilityDecisionEvidence>,
    raw_observations: Vec<ObservedObservation>,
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

impl ScenarioOutcomeRecord {
    pub(super) fn from_evidence(evidence: ScenarioOutcomeEvidence) -> Self {
        Self {
            execution_id: evidence.execution_id,
            authority_digest: evidence.authority_digest,
            installed_adapters: evidence.installed_adapters,
            capability_decisions: evidence.capability_decisions,
            raw_observations: evidence.raw_observations,
            observations: evidence.observations,
            artifacts: evidence.artifacts,
            negative_controls: evidence.negative_controls,
            failures: evidence.failures,
            skips: evidence.skips,
            attempt: evidence.attempt,
            duration: evidence.duration,
            teardown: evidence.teardown,
            outcome: evidence.outcome,
        }
    }

    #[must_use]
    pub(crate) const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub(crate) const fn authority_digest(&self) -> &EvidenceDigest {
        &self.authority_digest
    }

    #[must_use]
    pub(crate) fn installed_adapters(&self) -> &[InstalledAdapterReport] {
        &self.installed_adapters
    }

    #[must_use]
    pub(crate) fn capability_decisions(&self) -> &[CapabilityDecisionEvidence] {
        &self.capability_decisions
    }

    #[must_use]
    pub(crate) fn raw_observations(&self) -> &[ObservedObservation] {
        &self.raw_observations
    }

    #[must_use]
    pub(crate) fn observations(&self) -> &[TypedObservation] {
        &self.observations
    }

    #[must_use]
    pub(crate) const fn artifacts(&self) -> &ScenarioArtifactSet {
        &self.artifacts
    }

    #[must_use]
    pub(crate) fn negative_controls(&self) -> &[NegativeControlEvidence] {
        &self.negative_controls
    }

    #[must_use]
    pub(crate) fn failures(&self) -> &[ScenarioFailure] {
        &self.failures
    }

    #[must_use]
    pub(crate) fn skips(&self) -> &[ScenarioSkip] {
        &self.skips
    }

    #[must_use]
    pub(crate) const fn attempt(&self) -> u32 {
        self.attempt
    }

    #[must_use]
    pub(crate) const fn duration(&self) -> Duration {
        self.duration
    }

    #[must_use]
    pub(crate) const fn teardown(&self) -> &ScenarioTeardownEvidence {
        &self.teardown
    }

    #[must_use]
    pub(crate) const fn outcome(&self) -> ScenarioOutcome {
        self.outcome
    }
}
