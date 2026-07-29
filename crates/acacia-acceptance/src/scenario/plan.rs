use std::{fmt, rc::Rc};

use crate::{FixtureIdentity, GherkinScenarioId, ScenarioExecutionId, ScenarioMetadata};

use super::ScenarioTeardownReport;

#[derive(Clone, Debug)]
pub struct ScenarioPlan {
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
    fixture: FixtureIdentity,
    pub(super) evidence_sink: ScenarioTeardownSink,
}

impl ScenarioPlan {
    pub(crate) fn new(
        execution_id: ScenarioExecutionId,
        metadata: ScenarioMetadata,
        fixture: FixtureIdentity,
        evidence_sink: ScenarioTeardownSink,
    ) -> Result<Self, String> {
        if !metadata.execution_ids().contains(&execution_id) {
            return Err(format!(
                "scenario plan execution identity `{execution_id}` is not declared by metadata \
                 for `{}`",
                metadata.scenario_id
            ));
        }
        Ok(Self {
            execution_id,
            metadata,
            fixture,
            evidence_sink,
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
}

type TeardownRecorder = dyn Fn(&ScenarioExecutionId, ScenarioTeardownReport) -> Result<(), String>;

#[derive(Clone)]
pub struct ScenarioTeardownSink {
    recorder: Rc<TeardownRecorder>,
}

impl ScenarioTeardownSink {
    pub(crate) fn from_recorder(
        recorder: impl Fn(&ScenarioExecutionId, ScenarioTeardownReport) -> Result<(), String> + 'static,
    ) -> Self {
        Self {
            recorder: Rc::new(recorder),
        }
    }

    pub(super) fn record(
        &self,
        execution_id: &ScenarioExecutionId,
        report: ScenarioTeardownReport,
    ) -> Result<(), String> {
        (self.recorder)(execution_id, report)
    }
}

impl fmt::Debug for ScenarioTeardownSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScenarioTeardownSink")
            .finish_non_exhaustive()
    }
}
