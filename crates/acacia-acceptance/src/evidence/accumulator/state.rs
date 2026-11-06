use crate::{
    CapabilityExecutionDecision, FixtureIdentity, ScenarioTeardownReport,
    contract::ScenarioEvidenceAuthority,
};

use super::super::ScenarioSkip;
use super::{ScenarioCompletionDraft, ScenarioFailure};

#[derive(Clone, Debug)]
pub(in crate::evidence) struct EvidenceSeed {
    pub(in crate::evidence) authority: ScenarioEvidenceAuthority,
    pub(in crate::evidence) fixture: Option<FixtureIdentity>,
    pub(in crate::evidence) fixture_selection_step_expected: bool,
}

#[derive(Clone, Debug)]
pub(super) struct RunnableScenario {
    pub(super) authority: ScenarioEvidenceAuthority,
    pub(super) fixture: Option<FixtureIdentity>,
    pub(super) fixture_selection_step_expected: bool,
    pub(super) capability_decision: CapabilityExecutionDecision,
}

#[derive(Debug, Default)]
pub(super) struct RunningScenario {
    pub(super) fixture_steps_started: usize,
    pub(super) failures: Vec<ScenarioFailure>,
    pub(super) skips: Vec<ScenarioSkip>,
}

#[derive(Debug)]
pub(super) struct ScenarioCompletion {
    pub(super) draft: ScenarioCompletionDraft,
    pub(super) teardown: ScenarioTeardownReport,
}
