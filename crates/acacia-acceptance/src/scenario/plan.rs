use std::fmt;

use crate::{
    CapabilityExecutionDecision, FixtureIdentity, GherkinScenarioId, ScenarioExecutionId,
    ScenarioMetadata,
};

use super::{ScenarioCompletionDraft, ScenarioTeardownReport};

#[derive(Debug)]
pub struct ScenarioPlan {
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
    fixture: FixtureIdentity,
    capability_decision: CapabilityExecutionDecision,
    completion_sink: ScenarioCompletionSink,
}

impl ScenarioPlan {
    pub(crate) fn new(
        execution_id: ScenarioExecutionId,
        metadata: ScenarioMetadata,
        fixture: FixtureIdentity,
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
        if capability_decision.execution_id() != &execution_id {
            return Err(format!(
                "scenario plan execution identity `{execution_id}` does not match capability \
                 decision identity `{}`",
                capability_decision.execution_id()
            ));
        }
        Ok(Self {
            execution_id,
            metadata,
            fixture,
            capability_decision,
            completion_sink,
        })
    }

    #[must_use]
    pub const fn scenario_id(&self) -> &GherkinScenarioId {
        self.execution_id.scenario_id()
    }

    #[must_use]
    pub const fn execution_id(&self) -> &ScenarioExecutionId {
        &self.execution_id
    }

    #[must_use]
    pub const fn metadata(&self) -> &ScenarioMetadata {
        &self.metadata
    }

    #[must_use]
    pub const fn fixture(&self) -> &FixtureIdentity {
        &self.fixture
    }

    #[must_use]
    pub const fn capability_decision(&self) -> &CapabilityExecutionDecision {
        &self.capability_decision
    }

    pub(super) fn into_completion(
        self,
    ) -> (
        ScenarioExecutionId,
        CapabilityExecutionDecision,
        ScenarioCompletionSink,
    ) {
        (
            self.execution_id,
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
