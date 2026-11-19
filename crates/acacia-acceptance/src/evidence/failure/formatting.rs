use std::fmt;

use super::{
    ProcessFailureOutcomeView, ScenarioFailure, ScenarioFailureConstructionError,
    ScenarioFailureView,
};

impl fmt::Display for ScenarioFailureConstructionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::EmptyObservationInventory => "observation inventory failure is empty",
            Self::NonCanonicalObservationInventory => {
                "observation inventory failure IDs are contradictory or noncanonical"
            }
            Self::ContradictoryObservationSetError => {
                "observation-set failure payload does not describe a genuine error"
            }
            Self::InvalidRelationalCycle => {
                "relational observation cycle must contain at least two unique IDs"
            }
            Self::MatchingObservation => "a matching observation cannot become a mismatch failure",
            Self::AvailableCapability => {
                "an available capability cannot become a capability failure"
            }
            Self::EmptyProcessName => "process failure name must not be empty",
            Self::SuccessfulProcessExit => {
                "a successful process exit cannot become a process failure"
            }
            Self::ZeroProcessTimeout => "process failure timeout must be positive",
            Self::EmptyDiagnostic => "failure diagnostic must not be empty",
            Self::EmptyStepText => "step failure text must not be empty",
            Self::EmptyFixtureName => "fixture binding names must not be empty",
            Self::MatchingFixtureBinding => {
                "matching fixture identities cannot become a fixture-binding failure"
            }
            Self::EmptyTeardownFailure => "teardown failure resource and message must not be empty",
            Self::EqualArtifactDigests => {
                "equal artifact digests cannot become a digest-mismatch failure"
            }
            Self::EmptyEvidenceInventory => {
                "scenario evidence inventory failure must name missing evidence"
            }
            Self::NonCanonicalEvidenceInventory => {
                "scenario evidence inventory failure IDs must be sorted and unique"
            }
            Self::CaughtNegativeControl => {
                "a caught negative control cannot become a negative-control failure"
            }
        })
    }
}

impl std::error::Error for ScenarioFailureConstructionError {}

impl fmt::Display for ScenarioFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.view() {
            ScenarioFailureView::Hook {
                phase,
                error_kind,
                diagnostic,
            } => write!(
                formatter,
                "{phase:?} hook failed with {error_kind:?}: {diagnostic}"
            ),
            ScenarioFailureView::Step {
                phase,
                kind,
                source_line,
                text,
                error_kind,
                diagnostic,
            } => write!(
                formatter,
                "{phase:?} {kind:?} step at line {source_line} `{text}` failed with \
                 {error_kind:?}: {diagnostic}"
            ),
            ScenarioFailureView::FixtureBinding {
                expected,
                observed_source_kind,
                observed_name,
                observed_digest,
            } => write!(
                formatter,
                "fixture binding expected {} `{}` with digest `{}`, observed {} `{}` with digest \
                 {:?}",
                expected.source_kind.as_str(),
                expected.name,
                expected.content_digest,
                observed_source_kind.as_str(),
                observed_name,
                observed_digest
            ),
            ScenarioFailureView::ObservationSet(error) => write!(formatter, "{error}"),
            ScenarioFailureView::ObservationMismatch(observation) => write!(
                formatter,
                "observation `{}` did not match its reviewed contract; actual {:?}",
                observation.id(),
                observation.actual()
            ),
            ScenarioFailureView::EvidenceInventory(inventory) => write!(
                formatter,
                "scenario evidence is incomplete; missing_observations={:?}, \
                 missing_negative_controls={:?}",
                inventory.missing_observations(),
                inventory.missing_negative_controls()
            ),
            ScenarioFailureView::NegativeControl(control) => write!(
                formatter,
                "negative control `{}` mutation `{}` ended as `{}`",
                control.control_id(),
                control.mutation_id(),
                control.outcome()
            ),
            ScenarioFailureView::Adapter {
                adapter,
                phase,
                diagnostic,
            } => write!(
                formatter,
                "adapter `{}` failed during {phase:?}: {diagnostic}",
                adapter.as_str()
            ),
            ScenarioFailureView::Capability(decision) => write!(
                formatter,
                "capability `{}` preflight is {:?}",
                decision.requirement().capability.as_str(),
                decision.status()
            ),
            ScenarioFailureView::Process {
                process_name,
                outcome,
            } => match outcome {
                ProcessFailureOutcomeView::Exited(status) => write!(
                    formatter,
                    "process `{process_name}` exited unsuccessfully with `{status}`"
                ),
                ProcessFailureOutcomeView::TimedOut(timeout) => write!(
                    formatter,
                    "process `{process_name}` exceeded timeout of {timeout:?}"
                ),
            },
            ScenarioFailureView::Artifact {
                artifact_id,
                kind,
                expected_digest,
                actual_digest,
                diagnostic,
            } => write!(
                formatter,
                "artifact `{artifact_id}` failed with {kind:?}; expected_digest={expected_digest:?}, \
                 actual_digest={actual_digest:?}, diagnostic={diagnostic:?}"
            ),
            ScenarioFailureView::Teardown(failure) => write!(
                formatter,
                "teardown {} `{}` failed: {}",
                failure.phase, failure.resource, failure.message
            ),
            ScenarioFailureView::HarnessContract { code, diagnostic } => {
                write!(formatter, "harness contract `{code}` failed: {diagnostic}")
            }
        }
    }
}
