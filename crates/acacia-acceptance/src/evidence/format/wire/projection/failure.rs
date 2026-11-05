use std::time::Duration;

use acacia_validation::{EvidenceDigest, MutationId, MutationOutcome, NegativeControlId};

use crate::{
    FixtureSourceKind, ObservationId, ObservationUnit, ObservationValueKind, ScenarioAdapter,
    ScenarioAdapterFailurePhase, ScenarioArtifactFailureKind, ScenarioArtifactId,
    ScenarioHookErrorKind, ScenarioHookPhase, ScenarioStepErrorKind, ScenarioStepKind,
    ScenarioStepPhase, ScenarioTeardownPhase,
};

use super::super::failure::{
    WireAdapterFailurePhase, WireArtifactFailureKind, WireAuthorityBindingProblem,
    WireHookErrorKind, WireHookPhase, WireObservationEvaluationProblem, WireObservationSetProblem,
    WireProcessTerminal, WireScenarioFailure, WireStepErrorKind, WireStepKind, WireStepPhase,
};
use super::{
    QualificationCapabilityDecision, QualificationFixture, QualificationValidatedObservation,
    adapter, capability, control, fixture, fixture_source, observation, teardown_phase,
};

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(clippy::enum_variant_names)]
pub(crate) enum QualificationObservationEvaluationProblem {
    UnitMismatch {
        expected: ObservationUnit,
        actual: ObservationUnit,
    },
    ValueKindMismatch {
        expected: ObservationValueKind,
        actual: ObservationValueKind,
    },
    RelationalUnitMismatch {
        reference_observation_id: ObservationId,
        observed: ObservationUnit,
        reference: ObservationUnit,
    },
    RelationalValueKindMismatch {
        reference_observation_id: ObservationId,
        observed: ObservationValueKind,
        reference: ObservationValueKind,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(clippy::enum_variant_names)]
pub(crate) enum QualificationAuthorityBindingProblem {
    ArtifactMissing {
        artifact_id: ScenarioArtifactId,
    },
    ArtifactDigestMismatch {
        artifact_id: ScenarioArtifactId,
        expected: EvidenceDigest,
        actual: EvidenceDigest,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationObservationSetProblem {
    EmptyContract,
    DuplicateContractIds {
        observation_ids: Vec<ObservationId>,
    },
    Inventory {
        missing: Vec<ObservationId>,
        unexpected: Vec<ObservationId>,
        duplicate: Vec<ObservationId>,
    },
    InvalidObservation {
        observation_id: ObservationId,
        problem: QualificationObservationEvaluationProblem,
    },
    UnboundAuthority {
        observation_id: ObservationId,
        problem: QualificationAuthorityBindingProblem,
    },
    RelationalContractMissing {
        observation_id: ObservationId,
        reference_observation_id: ObservationId,
    },
    RelationalContractUnitMismatch {
        observation_id: ObservationId,
        reference_observation_id: ObservationId,
        observed: ObservationUnit,
        reference: ObservationUnit,
    },
    RelationalContractValueKindMismatch {
        observation_id: ObservationId,
        reference_observation_id: ObservationId,
        observed: ObservationValueKind,
        reference: ObservationValueKind,
    },
    RelationalRequirementMismatch {
        observation_id: ObservationId,
        reference_observation_id: ObservationId,
    },
    RelationalObservationMissing {
        observation_id: ObservationId,
        reference_observation_id: ObservationId,
    },
    RelationalCycle {
        observation_ids: Vec<ObservationId>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationProcessTerminal {
    ExitCode(i32),
    Signal(i32),
    Unknown,
    TimedOut(Duration),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationScenarioFailure {
    Hook {
        phase: ScenarioHookPhase,
        error_kind: ScenarioHookErrorKind,
        diagnostic: String,
    },
    Step {
        phase: ScenarioStepPhase,
        step_kind: ScenarioStepKind,
        source_line: u64,
        text: String,
        error_kind: ScenarioStepErrorKind,
        diagnostic: String,
    },
    FixtureBinding {
        expected: QualificationFixture,
        observed_source_kind: FixtureSourceKind,
        observed_name: String,
        observed_digest: Option<EvidenceDigest>,
    },
    ObservationSet {
        problem: QualificationObservationSetProblem,
    },
    ObservationMismatch {
        observation: QualificationValidatedObservation,
    },
    EvidenceInventory {
        missing_observations: Vec<ObservationId>,
        missing_negative_controls: Vec<NegativeControlId>,
    },
    NegativeControl {
        control_id: NegativeControlId,
        mutation_id: MutationId,
        outcome: MutationOutcome,
    },
    Adapter {
        adapter: ScenarioAdapter,
        phase: ScenarioAdapterFailurePhase,
        diagnostic: String,
    },
    Capability {
        decision: QualificationCapabilityDecision,
    },
    Process {
        process_name: String,
        terminal: QualificationProcessTerminal,
    },
    Artifact {
        artifact_id: ScenarioArtifactId,
        kind: ScenarioArtifactFailureKind,
        expected_digest: Option<EvidenceDigest>,
        actual_digest: Option<EvidenceDigest>,
        diagnostic: Option<String>,
    },
    Teardown {
        phase: ScenarioTeardownPhase,
        resource: String,
        message: String,
    },
    HarnessContract {
        code: crate::HarnessContractCode,
        diagnostic: String,
    },
}

pub(super) fn scenario_failure(
    value: &WireScenarioFailure,
) -> Result<QualificationScenarioFailure, String> {
    Ok(match value {
        WireScenarioFailure::Hook {
            phase,
            error_kind,
            diagnostic,
        } => QualificationScenarioFailure::Hook {
            phase: hook_phase(*phase),
            error_kind: hook_error_kind(*error_kind),
            diagnostic: diagnostic.clone(),
        },
        WireScenarioFailure::Step {
            phase,
            step_kind: kind,
            source_line,
            text,
            error_kind,
            diagnostic,
        } => QualificationScenarioFailure::Step {
            phase: step_phase(*phase),
            step_kind: step_kind(*kind),
            source_line: *source_line,
            text: text.clone(),
            error_kind: step_error_kind(*error_kind),
            diagnostic: diagnostic.clone(),
        },
        WireScenarioFailure::FixtureBinding {
            expected,
            observed_source_kind,
            observed_name,
            observed_digest,
        } => QualificationScenarioFailure::FixtureBinding {
            expected: fixture(expected)?,
            observed_source_kind: fixture_source(*observed_source_kind),
            observed_name: observed_name.clone(),
            observed_digest: observed_digest.clone(),
        },
        WireScenarioFailure::ObservationSet { problem } => {
            QualificationScenarioFailure::ObservationSet {
                problem: observation_problem(problem)?,
            }
        }
        WireScenarioFailure::ObservationMismatch { observation: value } => {
            QualificationScenarioFailure::ObservationMismatch {
                observation: observation::validated(value)?,
            }
        }
        WireScenarioFailure::EvidenceInventory {
            missing_observations,
            missing_negative_controls,
        } => QualificationScenarioFailure::EvidenceInventory {
            missing_observations: observation_ids(missing_observations)?,
            missing_negative_controls: missing_negative_controls.clone(),
        },
        WireScenarioFailure::NegativeControl {
            control_id,
            mutation_id,
            outcome,
        } => QualificationScenarioFailure::NegativeControl {
            control_id: control_id.clone(),
            mutation_id: mutation_id.clone(),
            outcome: control::mutation_outcome(*outcome),
        },
        WireScenarioFailure::Adapter {
            adapter: value,
            phase,
            diagnostic,
        } => QualificationScenarioFailure::Adapter {
            adapter: adapter(*value),
            phase: adapter_failure_phase(*phase),
            diagnostic: diagnostic.clone(),
        },
        WireScenarioFailure::Capability { decision } => QualificationScenarioFailure::Capability {
            decision: capability::decision(decision),
        },
        WireScenarioFailure::Process {
            process_name,
            terminal,
        } => QualificationScenarioFailure::Process {
            process_name: process_name.clone(),
            terminal: process_terminal(terminal),
        },
        WireScenarioFailure::Artifact {
            artifact_id,
            kind,
            expected_digest,
            actual_digest,
            diagnostic,
        } => QualificationScenarioFailure::Artifact {
            artifact_id: parse_artifact_id(artifact_id)?,
            kind: artifact_failure_kind(*kind),
            expected_digest: expected_digest.clone(),
            actual_digest: actual_digest.clone(),
            diagnostic: diagnostic.clone(),
        },
        WireScenarioFailure::Teardown {
            phase,
            resource,
            message,
        } => QualificationScenarioFailure::Teardown {
            phase: teardown_phase(phase)?,
            resource: resource.clone(),
            message: message.clone(),
        },
        WireScenarioFailure::HarnessContract { code, diagnostic } => {
            QualificationScenarioFailure::HarnessContract {
                code: crate::HarnessContractCode::parse(code).map_err(|error| error.to_string())?,
                diagnostic: diagnostic.clone(),
            }
        }
    })
}

fn observation_problem(
    value: &WireObservationSetProblem,
) -> Result<QualificationObservationSetProblem, String> {
    Ok(match value {
        WireObservationSetProblem::EmptyContract => {
            QualificationObservationSetProblem::EmptyContract
        }
        WireObservationSetProblem::DuplicateContractIds {
            observation_ids: ids,
        } => QualificationObservationSetProblem::DuplicateContractIds {
            observation_ids: observation_ids(ids)?,
        },
        WireObservationSetProblem::Inventory {
            missing,
            unexpected,
            duplicate,
        } => QualificationObservationSetProblem::Inventory {
            missing: observation_ids(missing)?,
            unexpected: observation_ids(unexpected)?,
            duplicate: observation_ids(duplicate)?,
        },
        WireObservationSetProblem::InvalidObservation {
            observation_id,
            problem,
        } => QualificationObservationSetProblem::InvalidObservation {
            observation_id: observation::observation_id(observation_id)?,
            problem: evaluation_problem(problem)?,
        },
        WireObservationSetProblem::UnboundAuthority {
            observation_id,
            problem,
        } => QualificationObservationSetProblem::UnboundAuthority {
            observation_id: observation::observation_id(observation_id)?,
            problem: authority_problem(problem)?,
        },
        WireObservationSetProblem::RelationalContractMissing {
            observation_id,
            reference_observation_id,
        } => QualificationObservationSetProblem::RelationalContractMissing {
            observation_id: observation::observation_id(observation_id)?,
            reference_observation_id: observation::observation_id(reference_observation_id)?,
        },
        WireObservationSetProblem::RelationalContractUnitMismatch {
            observation_id,
            reference_observation_id,
            observed,
            reference,
        } => QualificationObservationSetProblem::RelationalContractUnitMismatch {
            observation_id: observation::observation_id(observation_id)?,
            reference_observation_id: observation::observation_id(reference_observation_id)?,
            observed: observation::unit(*observed),
            reference: observation::unit(*reference),
        },
        WireObservationSetProblem::RelationalContractValueKindMismatch {
            observation_id,
            reference_observation_id,
            observed,
            reference,
        } => QualificationObservationSetProblem::RelationalContractValueKindMismatch {
            observation_id: observation::observation_id(observation_id)?,
            reference_observation_id: observation::observation_id(reference_observation_id)?,
            observed: observation::value_kind(*observed),
            reference: observation::value_kind(*reference),
        },
        WireObservationSetProblem::RelationalRequirementMismatch {
            observation_id,
            reference_observation_id,
        } => QualificationObservationSetProblem::RelationalRequirementMismatch {
            observation_id: observation::observation_id(observation_id)?,
            reference_observation_id: observation::observation_id(reference_observation_id)?,
        },
        WireObservationSetProblem::RelationalObservationMissing {
            observation_id,
            reference_observation_id,
        } => QualificationObservationSetProblem::RelationalObservationMissing {
            observation_id: observation::observation_id(observation_id)?,
            reference_observation_id: observation::observation_id(reference_observation_id)?,
        },
        WireObservationSetProblem::RelationalCycle {
            observation_ids: ids,
        } => QualificationObservationSetProblem::RelationalCycle {
            observation_ids: observation_ids(ids)?,
        },
    })
}

fn evaluation_problem(
    value: &WireObservationEvaluationProblem,
) -> Result<QualificationObservationEvaluationProblem, String> {
    Ok(match value {
        WireObservationEvaluationProblem::UnitMismatch { expected, actual } => {
            QualificationObservationEvaluationProblem::UnitMismatch {
                expected: observation::unit(*expected),
                actual: observation::unit(*actual),
            }
        }
        WireObservationEvaluationProblem::ValueKindMismatch { expected, actual } => {
            QualificationObservationEvaluationProblem::ValueKindMismatch {
                expected: observation::value_kind(*expected),
                actual: observation::value_kind(*actual),
            }
        }
        WireObservationEvaluationProblem::RelationalUnitMismatch {
            reference_observation_id,
            observed,
            reference,
        } => QualificationObservationEvaluationProblem::RelationalUnitMismatch {
            reference_observation_id: observation::observation_id(reference_observation_id)?,
            observed: observation::unit(*observed),
            reference: observation::unit(*reference),
        },
        WireObservationEvaluationProblem::RelationalValueKindMismatch {
            reference_observation_id,
            observed,
            reference,
        } => QualificationObservationEvaluationProblem::RelationalValueKindMismatch {
            reference_observation_id: observation::observation_id(reference_observation_id)?,
            observed: observation::value_kind(*observed),
            reference: observation::value_kind(*reference),
        },
    })
}

fn authority_problem(
    value: &WireAuthorityBindingProblem,
) -> Result<QualificationAuthorityBindingProblem, String> {
    Ok(match value {
        WireAuthorityBindingProblem::ArtifactMissing { artifact_id } => {
            QualificationAuthorityBindingProblem::ArtifactMissing {
                artifact_id: parse_artifact_id(artifact_id)?,
            }
        }
        WireAuthorityBindingProblem::ArtifactDigestMismatch {
            artifact_id,
            expected,
            actual,
        } => QualificationAuthorityBindingProblem::ArtifactDigestMismatch {
            artifact_id: parse_artifact_id(artifact_id)?,
            expected: expected.clone(),
            actual: actual.clone(),
        },
    })
}

fn observation_ids(values: &[String]) -> Result<Vec<ObservationId>, String> {
    values
        .iter()
        .map(|value| observation::observation_id(value))
        .collect()
}

fn parse_artifact_id(value: &str) -> Result<ScenarioArtifactId, String> {
    ScenarioArtifactId::parse(value).map_err(|error| error.to_string())
}

fn process_terminal(value: &WireProcessTerminal) -> QualificationProcessTerminal {
    match value {
        WireProcessTerminal::ExitCode { code } => QualificationProcessTerminal::ExitCode(*code),
        WireProcessTerminal::Signal { signal } => QualificationProcessTerminal::Signal(*signal),
        WireProcessTerminal::Unknown => QualificationProcessTerminal::Unknown,
        WireProcessTerminal::TimedOut { timeout } => QualificationProcessTerminal::TimedOut(
            Duration::new(timeout.seconds, timeout.nanoseconds),
        ),
    }
}

fn hook_phase(value: WireHookPhase) -> ScenarioHookPhase {
    match value {
        WireHookPhase::Before => ScenarioHookPhase::Before,
        WireHookPhase::After => ScenarioHookPhase::After,
    }
}

fn hook_error_kind(value: WireHookErrorKind) -> ScenarioHookErrorKind {
    match value {
        WireHookErrorKind::Execution => ScenarioHookErrorKind::Execution,
        WireHookErrorKind::Timeout => ScenarioHookErrorKind::Timeout,
        WireHookErrorKind::Panic => ScenarioHookErrorKind::Panic,
    }
}

pub(super) fn step_phase(value: WireStepPhase) -> ScenarioStepPhase {
    match value {
        WireStepPhase::Background => ScenarioStepPhase::Background,
        WireStepPhase::Scenario => ScenarioStepPhase::Scenario,
    }
}

pub(super) fn step_kind(value: WireStepKind) -> ScenarioStepKind {
    match value {
        WireStepKind::Given => ScenarioStepKind::Given,
        WireStepKind::When => ScenarioStepKind::When,
        WireStepKind::Then => ScenarioStepKind::Then,
    }
}

fn step_error_kind(value: WireStepErrorKind) -> ScenarioStepErrorKind {
    match value {
        WireStepErrorKind::MissingDefinition => ScenarioStepErrorKind::MissingDefinition,
        WireStepErrorKind::AmbiguousDefinition => ScenarioStepErrorKind::AmbiguousDefinition,
        WireStepErrorKind::Assertion => ScenarioStepErrorKind::Assertion,
        WireStepErrorKind::Execution => ScenarioStepErrorKind::Execution,
        WireStepErrorKind::Timeout => ScenarioStepErrorKind::Timeout,
        WireStepErrorKind::Panic => ScenarioStepErrorKind::Panic,
    }
}

fn adapter_failure_phase(value: WireAdapterFailurePhase) -> ScenarioAdapterFailurePhase {
    match value {
        WireAdapterFailurePhase::Installation => ScenarioAdapterFailurePhase::Installation,
        WireAdapterFailurePhase::Readback => ScenarioAdapterFailurePhase::Readback,
        WireAdapterFailurePhase::Execution => ScenarioAdapterFailurePhase::Execution,
        WireAdapterFailurePhase::Close => ScenarioAdapterFailurePhase::Close,
    }
}

fn artifact_failure_kind(value: WireArtifactFailureKind) -> ScenarioArtifactFailureKind {
    match value {
        WireArtifactFailureKind::Capture => ScenarioArtifactFailureKind::Capture,
        WireArtifactFailureKind::DigestMismatch => ScenarioArtifactFailureKind::DigestMismatch,
        WireArtifactFailureKind::Missing => ScenarioArtifactFailureKind::Missing,
        WireArtifactFailureKind::Publication => ScenarioArtifactFailureKind::Publication,
    }
}
