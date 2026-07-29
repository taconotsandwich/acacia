use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::{
    CapabilityExecutionDecision, InstalledAdapterReport, NegativeControlEvidence,
    ObservedObservation, ScenarioArtifact, ScenarioArtifactSet, ScenarioFailure, ScenarioSkip,
};

#[derive(Debug)]
pub(crate) struct ScenarioEvidenceDraft {
    started_at: Instant,
    observations: Vec<ObservedObservation>,
    artifacts: ScenarioArtifactSet,
    negative_controls: Vec<NegativeControlEvidence>,
    failures: Vec<ScenarioFailure>,
    skips: Vec<ScenarioSkip>,
}

impl ScenarioEvidenceDraft {
    pub(crate) fn new() -> Self {
        Self {
            started_at: Instant::now(),
            observations: Vec::new(),
            artifacts: ScenarioArtifactSet::default(),
            negative_controls: Vec::new(),
            failures: Vec::new(),
            skips: Vec::new(),
        }
    }

    pub(crate) fn record_observation(&mut self, observation: ObservedObservation) {
        self.observations.push(observation);
    }

    pub(crate) fn record_artifact(&mut self, artifact: ScenarioArtifact) -> Result<(), String> {
        let mut artifacts = self.artifacts.artifacts().cloned().collect::<Vec<_>>();
        artifacts.push(artifact);
        self.artifacts = ScenarioArtifactSet::new(artifacts).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(crate) fn record_negative_control(
        &mut self,
        evidence: NegativeControlEvidence,
    ) -> Result<(), String> {
        if self.contains_negative_control(evidence.control_id()) {
            return Err(format!(
                "negative control `{}` was recorded more than once",
                evidence.control_id()
            ));
        }
        self.negative_controls.push(evidence);
        Ok(())
    }

    pub(crate) fn contains_negative_control(
        &self,
        control_id: &acacia_validation::NegativeControlId,
    ) -> bool {
        self.negative_controls
            .iter()
            .any(|recorded| recorded.control_id() == control_id)
    }

    pub(crate) fn record_failure(&mut self, failure: ScenarioFailure) {
        self.failures.push(failure);
    }

    pub(crate) fn record_skip(&mut self, skip: ScenarioSkip) {
        self.skips.push(skip);
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    pub(crate) fn complete(
        self,
        workspace_root: Option<PathBuf>,
        installed_adapters: Vec<InstalledAdapterReport>,
        capability_decision: CapabilityExecutionDecision,
        duration: Duration,
    ) -> ScenarioCompletionDraft {
        ScenarioCompletionDraft {
            workspace_root,
            installed_adapters,
            capability_decision,
            observations: self.observations,
            artifacts: self.artifacts,
            negative_controls: self.negative_controls,
            failures: self.failures,
            skips: self.skips,
            duration,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ScenarioCompletionDraft {
    pub(crate) workspace_root: Option<PathBuf>,
    pub(crate) installed_adapters: Vec<InstalledAdapterReport>,
    pub(crate) capability_decision: CapabilityExecutionDecision,
    pub(crate) observations: Vec<ObservedObservation>,
    pub(crate) artifacts: ScenarioArtifactSet,
    pub(crate) negative_controls: Vec<NegativeControlEvidence>,
    pub(crate) failures: Vec<ScenarioFailure>,
    pub(crate) skips: Vec<ScenarioSkip>,
    pub(crate) duration: Duration,
}
