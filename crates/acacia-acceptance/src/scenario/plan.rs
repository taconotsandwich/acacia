use crate::{CapabilityExecutionDecision, FixtureIdentity, ScenarioExecutionId, ScenarioId, ScenarioMetadata};

#[derive(Debug)]
pub struct ScenarioPlan {
    execution_id: ScenarioExecutionId,
    metadata: ScenarioMetadata,
    fixture: Option<FixtureIdentity>,
    capability_decision: CapabilityExecutionDecision,
}

impl ScenarioPlan {
    pub fn new(
        execution_id: ScenarioExecutionId,
        metadata: ScenarioMetadata,
        fixture: Option<FixtureIdentity>,
        capability_decision: CapabilityExecutionDecision,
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
        })
    }

    #[must_use]
    pub const fn scenario_id(&self) -> &ScenarioId {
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
}
