use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use crate::{
    ProcessExitTerminal, ProcessFailureOutcomeView, ScenarioAdapterFailurePhase,
    ScenarioArtifactFailureKind, ScenarioFailure, ScenarioFailureView, ScenarioHookErrorKind,
    ScenarioHookPhase, ScenarioStepErrorKind, ScenarioStepKind, ScenarioStepPhase,
};

use super::{
    capability::WireCapabilityDecision,
    control::WireMutationOutcome,
    fixture::{WireFixture, WireFixtureSourceKind},
    observation::WireValidatedObservation,
    scalar::{WireAdapter, WireDuration, WireScalarError, usize_u64},
};

mod observation_problem;
pub(in crate::evidence::format::wire) use observation_problem::{
    WireAuthorityBindingProblem, WireObservationEvaluationProblem, WireObservationSetProblem,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireHookPhase {
    Before,
    After,
}

impl From<ScenarioHookPhase> for WireHookPhase {
    fn from(value: ScenarioHookPhase) -> Self {
        match value {
            ScenarioHookPhase::Before => Self::Before,
            ScenarioHookPhase::After => Self::After,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireHookErrorKind {
    Execution,
    Timeout,
    Panic,
}

impl From<ScenarioHookErrorKind> for WireHookErrorKind {
    fn from(value: ScenarioHookErrorKind) -> Self {
        match value {
            ScenarioHookErrorKind::Execution => Self::Execution,
            ScenarioHookErrorKind::Timeout => Self::Timeout,
            ScenarioHookErrorKind::Panic => Self::Panic,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireStepPhase {
    Background,
    Scenario,
}

impl From<ScenarioStepPhase> for WireStepPhase {
    fn from(value: ScenarioStepPhase) -> Self {
        match value {
            ScenarioStepPhase::Background => Self::Background,
            ScenarioStepPhase::Scenario => Self::Scenario,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireStepKind {
    Given,
    When,
    Then,
}

impl From<ScenarioStepKind> for WireStepKind {
    fn from(value: ScenarioStepKind) -> Self {
        match value {
            ScenarioStepKind::Given => Self::Given,
            ScenarioStepKind::When => Self::When,
            ScenarioStepKind::Then => Self::Then,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireStepErrorKind {
    MissingDefinition,
    AmbiguousDefinition,
    Assertion,
    Execution,
    Timeout,
    Panic,
}

impl From<ScenarioStepErrorKind> for WireStepErrorKind {
    fn from(value: ScenarioStepErrorKind) -> Self {
        match value {
            ScenarioStepErrorKind::MissingDefinition => Self::MissingDefinition,
            ScenarioStepErrorKind::AmbiguousDefinition => Self::AmbiguousDefinition,
            ScenarioStepErrorKind::Assertion => Self::Assertion,
            ScenarioStepErrorKind::Execution => Self::Execution,
            ScenarioStepErrorKind::Timeout => Self::Timeout,
            ScenarioStepErrorKind::Panic => Self::Panic,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireAdapterFailurePhase {
    Installation,
    Readback,
    Execution,
    Close,
}

impl From<ScenarioAdapterFailurePhase> for WireAdapterFailurePhase {
    fn from(value: ScenarioAdapterFailurePhase) -> Self {
        match value {
            ScenarioAdapterFailurePhase::Installation => Self::Installation,
            ScenarioAdapterFailurePhase::Readback => Self::Readback,
            ScenarioAdapterFailurePhase::Execution => Self::Execution,
            ScenarioAdapterFailurePhase::Close => Self::Close,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireProcessTerminal {
    ExitCode { code: i32 },
    Signal { signal: i32 },
    Unknown,
    TimedOut { timeout: WireDuration },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "category", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireScenarioFailure {
    Hook {
        phase: WireHookPhase,
        error_kind: WireHookErrorKind,
        diagnostic: String,
    },
    Step {
        phase: WireStepPhase,
        step_kind: WireStepKind,
        source_line: u64,
        text: String,
        error_kind: WireStepErrorKind,
        diagnostic: String,
    },
    FixtureBinding {
        expected: WireFixture,
        observed_source_kind: WireFixtureSourceKind,
        observed_name: String,
        observed_digest: Option<EvidenceDigest>,
    },
    ObservationSet {
        problem: WireObservationSetProblem,
    },
    ObservationMismatch {
        observation: WireValidatedObservation,
    },
    EvidenceInventory {
        missing_observations: Vec<String>,
        missing_negative_controls: Vec<acacia_validation::NegativeControlId>,
    },
    NegativeControl {
        control_id: acacia_validation::NegativeControlId,
        mutation_id: acacia_validation::MutationId,
        outcome: WireMutationOutcome,
    },
    Adapter {
        adapter: WireAdapter,
        phase: WireAdapterFailurePhase,
        diagnostic: String,
    },
    Capability {
        decision: WireCapabilityDecision,
    },
    Process {
        process_name: String,
        terminal: WireProcessTerminal,
    },
    Artifact {
        artifact_id: String,
        kind: WireArtifactFailureKind,
        expected_digest: Option<EvidenceDigest>,
        actual_digest: Option<EvidenceDigest>,
        diagnostic: Option<String>,
    },
    Teardown {
        phase: String,
        resource: String,
        message: String,
    },
    HarnessContract {
        code: String,
        diagnostic: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireArtifactFailureKind {
    Capture,
    DigestMismatch,
    Missing,
    Publication,
}

impl From<ScenarioArtifactFailureKind> for WireArtifactFailureKind {
    fn from(value: ScenarioArtifactFailureKind) -> Self {
        match value {
            ScenarioArtifactFailureKind::Capture => Self::Capture,
            ScenarioArtifactFailureKind::DigestMismatch => Self::DigestMismatch,
            ScenarioArtifactFailureKind::Missing => Self::Missing,
            ScenarioArtifactFailureKind::Publication => Self::Publication,
        }
    }
}

impl WireScenarioFailure {
    pub(super) fn from_failure(value: &ScenarioFailure) -> Result<Self, WireScalarError> {
        Ok(match value.view() {
            ScenarioFailureView::Hook {
                phase,
                error_kind,
                diagnostic,
            } => Self::Hook {
                phase: phase.into(),
                error_kind: error_kind.into(),
                diagnostic: diagnostic.to_owned(),
            },
            ScenarioFailureView::Step {
                phase,
                kind,
                source_line,
                text,
                error_kind,
                diagnostic,
            } => Self::Step {
                phase: phase.into(),
                step_kind: kind.into(),
                source_line: usize_u64(source_line.get(), "failure source line")?,
                text: text.to_owned(),
                error_kind: error_kind.into(),
                diagnostic: diagnostic.to_owned(),
            },
            ScenarioFailureView::FixtureBinding {
                expected,
                observed_source_kind,
                observed_name,
                observed_digest,
            } => Self::FixtureBinding {
                expected: WireFixture::from_identity(expected),
                observed_source_kind: observed_source_kind.into(),
                observed_name: observed_name.to_owned(),
                observed_digest: observed_digest.cloned(),
            },
            ScenarioFailureView::ObservationSet(problem) => Self::ObservationSet {
                problem: WireObservationSetProblem::from_error(problem),
            },
            ScenarioFailureView::ObservationMismatch(observation) => Self::ObservationMismatch {
                observation: WireValidatedObservation::from_typed(observation),
            },
            ScenarioFailureView::EvidenceInventory(inventory) => Self::EvidenceInventory {
                missing_observations: inventory
                    .missing_observations()
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                missing_negative_controls: inventory.missing_negative_controls().to_vec(),
            },
            ScenarioFailureView::NegativeControl(control) => Self::NegativeControl {
                control_id: control.control_id().clone(),
                mutation_id: control.mutation_id().clone(),
                outcome: control.outcome().into(),
            },
            ScenarioFailureView::Adapter {
                adapter,
                phase,
                diagnostic,
            } => Self::Adapter {
                adapter: adapter.into(),
                phase: phase.into(),
                diagnostic: diagnostic.to_owned(),
            },
            ScenarioFailureView::Capability(decision) => Self::Capability {
                decision: WireCapabilityDecision::from_evidence(decision)?,
            },
            ScenarioFailureView::Process {
                process_name,
                outcome,
            } => Self::Process {
                process_name: process_name.to_owned(),
                terminal: match outcome {
                    ProcessFailureOutcomeView::Exited(ProcessExitTerminal::Code(code)) => {
                        WireProcessTerminal::ExitCode { code }
                    }
                    ProcessFailureOutcomeView::Exited(ProcessExitTerminal::Signal(signal)) => {
                        WireProcessTerminal::Signal { signal }
                    }
                    ProcessFailureOutcomeView::Exited(ProcessExitTerminal::Unknown) => {
                        WireProcessTerminal::Unknown
                    }
                    ProcessFailureOutcomeView::TimedOut(timeout) => WireProcessTerminal::TimedOut {
                        timeout: WireDuration::from_duration(timeout),
                    },
                },
            },
            ScenarioFailureView::Artifact {
                artifact_id,
                kind,
                expected_digest,
                actual_digest,
                diagnostic,
            } => Self::Artifact {
                artifact_id: artifact_id.as_str().to_owned(),
                kind: kind.into(),
                expected_digest: expected_digest.cloned(),
                actual_digest: actual_digest.cloned(),
                diagnostic: diagnostic.map(str::to_owned),
            },
            ScenarioFailureView::Teardown(failure) => Self::Teardown {
                phase: failure.phase.as_str().to_owned(),
                resource: failure.resource.clone(),
                message: failure.message.clone(),
            },
            ScenarioFailureView::HarnessContract { code, diagnostic } => Self::HarnessContract {
                code: code.as_str().to_owned(),
                diagnostic: diagnostic.to_owned(),
            },
        })
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Hook { diagnostic, .. } | Self::Adapter { diagnostic, .. } => {
                require_nonblank(diagnostic, "failure diagnostic")?;
            }
            Self::Step {
                source_line,
                text,
                diagnostic,
                ..
            } => {
                if *source_line == 0 {
                    return Err("step failure source line must be positive".to_owned());
                }
                require_nonblank(text, "step failure text")?;
                require_nonblank(diagnostic, "step failure diagnostic")?;
            }
            Self::FixtureBinding {
                expected,
                observed_name,
                observed_source_kind,
                observed_digest,
            } => {
                expected.validate()?;
                require_nonblank(observed_name, "observed fixture name")?;
                if expected.source_kind == *observed_source_kind
                    && expected.name == *observed_name
                    && observed_digest.as_ref() == Some(&expected.source_digest)
                {
                    return Err("fixture-binding failure records an exact match".to_owned());
                }
            }
            Self::ObservationSet { problem } => problem.validate()?,
            Self::ObservationMismatch { observation } => {
                observation.validate()?;
                if observation.verdict != super::observation::WireObservationVerdict::Mismatch {
                    return Err("observation-mismatch failure contains a match".to_owned());
                }
            }
            Self::EvidenceInventory {
                missing_observations,
                missing_negative_controls,
            } => {
                if missing_observations.is_empty() && missing_negative_controls.is_empty() {
                    return Err("evidence-inventory failure is empty".to_owned());
                }
                for id in missing_observations {
                    crate::ObservationId::parse(id)
                        .map_err(|error| format!("invalid missing observation ID: {error}"))?;
                }
                if !missing_observations
                    .windows(2)
                    .all(|pair| pair[0] < pair[1])
                {
                    return Err(
                        "missing observation IDs must be strictly ordered and unique".to_owned(),
                    );
                }
                if !missing_negative_controls
                    .windows(2)
                    .all(|pair| pair[0] < pair[1])
                {
                    return Err(
                        "missing negative-control IDs must be strictly ordered and unique"
                            .to_owned(),
                    );
                }
            }
            Self::NegativeControl { outcome, .. } => {
                if *outcome == WireMutationOutcome::Caught {
                    return Err("negative-control failure records a caught mutation".to_owned());
                }
            }
            Self::Capability { decision } => {
                decision.validate()?;
                if decision.status() == crate::CapabilityPreflightStatus::Available {
                    return Err("capability failure records an available decision".to_owned());
                }
            }
            Self::Process {
                process_name,
                terminal,
            } => {
                require_nonblank(process_name, "process name")?;
                match terminal {
                    WireProcessTerminal::ExitCode { code: 0 } => {
                        return Err("process failure records a successful exit code".to_owned());
                    }
                    WireProcessTerminal::Signal { signal } if *signal <= 0 => {
                        return Err("process failure signal must be positive".to_owned());
                    }
                    WireProcessTerminal::TimedOut { timeout } => {
                        timeout.validate()?;
                        if timeout.is_zero() {
                            return Err("process failure timeout must be positive".to_owned());
                        }
                    }
                    WireProcessTerminal::ExitCode { .. }
                    | WireProcessTerminal::Signal { .. }
                    | WireProcessTerminal::Unknown => {}
                }
            }
            Self::Artifact {
                artifact_id,
                kind,
                expected_digest,
                actual_digest,
                diagnostic,
            } => {
                crate::ScenarioArtifactId::parse(artifact_id)
                    .map_err(|error| format!("invalid failure artifact ID: {error}"))?;
                let valid_shape = match kind {
                    WireArtifactFailureKind::Capture | WireArtifactFailureKind::Publication => {
                        diagnostic.is_some() && expected_digest.is_none() && actual_digest.is_none()
                    }
                    WireArtifactFailureKind::DigestMismatch => {
                        diagnostic.is_none()
                            && expected_digest.is_some()
                            && actual_digest.is_some()
                            && expected_digest != actual_digest
                    }
                    WireArtifactFailureKind::Missing => {
                        diagnostic.is_none() && expected_digest.is_none() && actual_digest.is_none()
                    }
                };
                if !valid_shape {
                    return Err("artifact failure fields do not match its kind".to_owned());
                }
                if let Some(diagnostic) = diagnostic {
                    require_nonblank(diagnostic, "artifact failure diagnostic")?;
                }
            }
            Self::Teardown {
                phase,
                resource,
                message,
            } => {
                require_teardown_phase(phase)?;
                require_nonblank(resource, "teardown failure resource")?;
                require_nonblank(message, "teardown failure message")?;
            }
            Self::HarnessContract { code, diagnostic } => {
                crate::HarnessContractCode::parse(code)
                    .map_err(|error| format!("invalid harness-contract code: {error}"))?;
                require_nonblank(diagnostic, "harness-contract diagnostic")?;
            }
        }
        Ok(())
    }
}

fn require_nonblank(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("{field} must not be blank"))
    } else {
        Ok(())
    }
}

fn require_teardown_phase(value: &str) -> Result<(), String> {
    if matches!(
        value,
        "exit-play"
            | "terminate-process-trees"
            | "reap-processes"
            | "close-adapters"
            | "remove-workspace"
    ) {
        Ok(())
    } else {
        Err(format!("unknown teardown phase `{value}`"))
    }
}
