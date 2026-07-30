use std::fmt;

use crate::{
    contract::ScenarioEvidenceAuthority, CapabilityExecutionDecision, FixtureIdentity,
    GherkinScenarioId, ScenarioExecutionId, ScenarioMetadata,
};

use super::{ScenarioCompletionDraft, ScenarioTeardownReport};

#[derive(Debug)]
pub struct ScenarioPlan {
    authority: ScenarioEvidenceAuthority,
    fixture: Option<FixtureIdentity>,
    capability_decision: CapabilityExecutionDecision,
    completion_sink: ScenarioCompletionSink,
}

impl ScenarioPlan {
    pub(crate) fn new(
        execution_id: ScenarioExecutionId,
        metadata: ScenarioMetadata,
        authority: ScenarioEvidenceAuthority,
        fixture: Option<FixtureIdentity>,
        capability_decision: CapabilityExecutionDecision,
        completion_sink: ScenarioCompletionSink,
    ) -> Result<Self, String> {
        if !metadata.execution_ids().contains(&execution_id) {
            return Err(format!(
                "scenario plan execution identity `{execution_id}` is not declared by metadata \
                 for `{}`",
                metadata.scenario_id
            ));
        }
        if authority.execution_id() != &execution_id {
            return Err(format!(
                "scenario plan execution identity `{execution_id}` does not match sealed \
                 evidence authority identity `{}`",
                authority.execution_id()
            ));
        }
        if authority.metadata() != &metadata {
            return Err(format!(
                "scenario plan metadata for execution identity `{execution_id}` differs from \
                 its sealed evidence authority"
            ));
        }
        if capability_decision.execution_id() != &execution_id {
            return Err(format!(
                "scenario plan execution identity `{execution_id}` does not match capability \
                 decision identity `{}`",
                capability_decision.execution_id()
            ));
        }
        Ok(Self {
            authority,
            fixture,
            capability_decision,
            completion_sink,
        })
    }

    #[must_use]
    pub const fn scenario_id(&self) -> &GherkinScenarioId {
        self.authority.execution_id().scenario_id()
    }

    #[must_use]
    pub const fn execution_id(&self) -> &ScenarioExecutionId {
        self.authority.execution_id()
    }

    #[must_use]
    pub const fn metadata(&self) -> &ScenarioMetadata {
        self.authority.metadata()
    }

    #[must_use]
    pub fn fixture(&self) -> &FixtureIdentity {
        self.fixture
            .as_ref()
            .expect("scenario plan has no explicit project fixture binding")
    }

    #[must_use]
    pub const fn optional_fixture(&self) -> Option<&FixtureIdentity> {
        self.fixture.as_ref()
    }

    #[must_use]
    pub const fn capability_decision(&self) -> &CapabilityExecutionDecision {
        &self.capability_decision
    }

    pub(crate) const fn evidence_authority(&self) -> &ScenarioEvidenceAuthority {
        &self.authority
    }

    pub(super) fn into_completion(
        self,
    ) -> (
        ScenarioExecutionId,
        CapabilityExecutionDecision,
        ScenarioCompletionSink,
    ) {
        (
            self.authority.execution_id().clone(),
            self.capability_decision,
            self.completion_sink,
        )
    }
}

type CompletionRecorder = dyn FnOnce(
    &ScenarioExecutionId,
    ScenarioCompletionDraft,
    ScenarioTeardownReport,
) -> Result<(), String>;

pub struct ScenarioCompletionSink {
    recorder: Box<CompletionRecorder>,
}

impl ScenarioCompletionSink {
    pub(crate) fn from_recorder(
        recorder: impl FnOnce(
                &ScenarioExecutionId,
                ScenarioCompletionDraft,
                ScenarioTeardownReport,
            ) -> Result<(), String>
            + 'static,
    ) -> Self {
        Self {
            recorder: Box::new(recorder),
        }
    }

    pub(super) fn record(
        self,
        execution_id: &ScenarioExecutionId,
        draft: ScenarioCompletionDraft,
        report: ScenarioTeardownReport,
    ) -> Result<(), String> {
        (self.recorder)(execution_id, draft, report)
    }
}

impl fmt::Debug for ScenarioCompletionSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScenarioCompletionSink")
            .finish_non_exhaustive()
    }
}
