#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioFailureCategory {
    Hook,
    Step,
    FixtureBinding,
    ObservationContract,
    ObservationInventory,
    EvidenceInventory,
    ObservationMismatch,
    NegativeControl,
    Adapter,
    Capability,
    Process,
    Artifact,
    Teardown,
    HarnessContract,
}

impl ScenarioFailureCategory {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::Step => "step",
            Self::FixtureBinding => "fixture-binding",
            Self::ObservationContract => "observation-contract",
            Self::ObservationInventory => "observation-inventory",
            Self::EvidenceInventory => "evidence-inventory",
            Self::ObservationMismatch => "observation-mismatch",
            Self::NegativeControl => "negative-control",
            Self::Adapter => "adapter",
            Self::Capability => "capability",
            Self::Process => "process",
            Self::Artifact => "artifact",
            Self::Teardown => "teardown",
            Self::HarnessContract => "harness-contract",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioHookPhase {
    Before,
    After,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioHookErrorKind {
    Execution,
    Timeout,
    Panic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioStepPhase {
    Background,
    Scenario,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioStepKind {
    Given,
    When,
    Then,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioStepErrorKind {
    MissingDefinition,
    AmbiguousDefinition,
    Assertion,
    Execution,
    Timeout,
    Panic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioAdapterFailurePhase {
    Installation,
    Readback,
    Execution,
    Close,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioArtifactFailureKind {
    Capture,
    DigestMismatch,
    Missing,
    Publication,
}
