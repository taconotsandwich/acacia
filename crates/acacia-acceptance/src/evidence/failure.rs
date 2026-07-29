use std::{num::NonZeroUsize, process::ExitStatus, time::Duration};

use acacia_validation::{EvidenceDigest, MutationId, MutationOutcome, NegativeControlId};

use crate::{
    CapabilityPreflightStatus, FixtureIdentity, FixtureSourceKind, ScenarioAdapter,
    ScenarioTeardownFailure,
};

use super::{
    artifact::ScenarioArtifactId,
    model::CapabilityDecisionEvidence,
    observation::{ObservationId, ObservationSetError, ObservationVerdict, TypedObservation},
};

mod control;
mod formatting;
mod identity;
mod inventory;
mod kind;
mod validation;

pub use control::ScenarioNegativeControlFailure;
pub use identity::{HarnessContractCode, HarnessContractCodeError};
pub use inventory::ScenarioEvidenceInventoryFailure;
pub use kind::{
    ScenarioAdapterFailurePhase, ScenarioArtifactFailureKind, ScenarioFailureCategory,
    ScenarioHookErrorKind, ScenarioHookPhase, ScenarioStepErrorKind, ScenarioStepKind,
    ScenarioStepPhase,
};

use validation::{
    validate_diagnostic, validate_fixture_binding, validate_observation_set_error,
    validate_process_name, validate_step_text, validate_teardown_failure,
};

#[derive(Clone, Debug, Eq, PartialEq)]
enum ProcessFailureOutcome {
    Exited(ProcessExitTerminal),
    TimedOut(Duration),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessExitTerminal {
    Code(i32),
    Signal(i32),
    Unknown,
}

impl ProcessExitTerminal {
    fn capture(status: ExitStatus) -> Self {
        if let Some(code) = status.code() {
            return Self::Code(code);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt as _;

            if let Some(signal) = status.signal() {
                return Self::Signal(signal);
            }
        }
        Self::Unknown
    }
}

impl std::fmt::Display for ProcessExitTerminal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(code) => write!(formatter, "exit code {code}"),
            Self::Signal(signal) => write!(formatter, "signal {signal}"),
            Self::Unknown => formatter.write_str("unknown terminal status"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ArtifactFailureDetail {
    Capture {
        diagnostic: String,
    },
    DigestMismatch {
        expected: EvidenceDigest,
        actual: EvidenceDigest,
    },
    Missing,
    Publication {
        diagnostic: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ScenarioFailureDetail {
    Hook {
        phase: ScenarioHookPhase,
        error_kind: ScenarioHookErrorKind,
        diagnostic: String,
    },
    Step {
        phase: ScenarioStepPhase,
        kind: ScenarioStepKind,
        source_line: NonZeroUsize,
        text: String,
        error_kind: ScenarioStepErrorKind,
        diagnostic: String,
    },
    FixtureBinding {
        expected: FixtureIdentity,
        observed_source_kind: FixtureSourceKind,
        observed_name: String,
        observed_digest: Option<EvidenceDigest>,
    },
    ObservationSet(ObservationSetError),
    ObservationMismatch(TypedObservation),
    EvidenceInventory(ScenarioEvidenceInventoryFailure),
    NegativeControl(ScenarioNegativeControlFailure),
    Adapter {
        adapter: ScenarioAdapter,
        phase: ScenarioAdapterFailurePhase,
        diagnostic: String,
    },
    Capability(CapabilityDecisionEvidence),
    Process {
        process_name: String,
        outcome: ProcessFailureOutcome,
    },
    Artifact {
        artifact_id: ScenarioArtifactId,
        detail: ArtifactFailureDetail,
    },
    Teardown(ScenarioTeardownFailure),
    HarnessContract {
        code: HarnessContractCode,
        diagnostic: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioFailure {
    detail: ScenarioFailureDetail,
}

#[derive(Clone, Copy, Debug)]
pub enum ProcessFailureOutcomeView {
    Exited(ProcessExitTerminal),
    TimedOut(Duration),
}

#[derive(Clone, Copy, Debug)]
pub enum ScenarioFailureView<'a> {
    Hook {
        phase: ScenarioHookPhase,
        error_kind: ScenarioHookErrorKind,
        diagnostic: &'a str,
    },
    Step {
        phase: ScenarioStepPhase,
        kind: ScenarioStepKind,
        source_line: NonZeroUsize,
        text: &'a str,
        error_kind: ScenarioStepErrorKind,
        diagnostic: &'a str,
    },
    FixtureBinding {
        expected: &'a FixtureIdentity,
        observed_source_kind: FixtureSourceKind,
        observed_name: &'a str,
        observed_digest: Option<&'a EvidenceDigest>,
    },
    ObservationSet(&'a ObservationSetError),
    ObservationMismatch(&'a TypedObservation),
    EvidenceInventory(&'a ScenarioEvidenceInventoryFailure),
    NegativeControl(&'a ScenarioNegativeControlFailure),
    Adapter {
        adapter: ScenarioAdapter,
        phase: ScenarioAdapterFailurePhase,
        diagnostic: &'a str,
    },
    Capability(&'a CapabilityDecisionEvidence),
    Process {
        process_name: &'a str,
        outcome: ProcessFailureOutcomeView,
    },
    Artifact {
        artifact_id: &'a ScenarioArtifactId,
        kind: ScenarioArtifactFailureKind,
        expected_digest: Option<&'a EvidenceDigest>,
        actual_digest: Option<&'a EvidenceDigest>,
        diagnostic: Option<&'a str>,
    },
    Teardown(&'a ScenarioTeardownFailure),
    HarnessContract {
        code: &'a HarnessContractCode,
        diagnostic: &'a str,
    },
}

impl ScenarioFailure {
    pub fn hook(
        phase: ScenarioHookPhase,
        error_kind: ScenarioHookErrorKind,
        diagnostic: impl Into<String>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::Hook {
                phase,
                error_kind,
                diagnostic: validate_diagnostic(diagnostic)?,
            },
        })
    }

    pub fn step(
        phase: ScenarioStepPhase,
        kind: ScenarioStepKind,
        source_line: NonZeroUsize,
        text: impl Into<String>,
        error_kind: ScenarioStepErrorKind,
        diagnostic: impl Into<String>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::Step {
                phase,
                kind,
                source_line,
                text: validate_step_text(text)?,
                error_kind,
                diagnostic: validate_diagnostic(diagnostic)?,
            },
        })
    }

    pub fn fixture_binding(
        expected: FixtureIdentity,
        observed_source_kind: FixtureSourceKind,
        observed_name: impl Into<String>,
        observed_digest: Option<EvidenceDigest>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        let observed_name = observed_name.into();
        validate_fixture_binding(
            &expected,
            observed_source_kind,
            &observed_name,
            observed_digest.as_ref(),
        )?;
        Ok(Self {
            detail: ScenarioFailureDetail::FixtureBinding {
                expected,
                observed_source_kind,
                observed_name,
                observed_digest,
            },
        })
    }

    pub fn from_observation_set_error(
        error: ObservationSetError,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        validate_observation_set_error(&error)?;
        Ok(Self {
            detail: ScenarioFailureDetail::ObservationSet(error),
        })
    }

    pub fn observation_mismatch(
        observation: TypedObservation,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if observation.verdict() != ObservationVerdict::Mismatch {
            return Err(ScenarioFailureConstructionError::MatchingObservation);
        }
        Ok(Self {
            detail: ScenarioFailureDetail::ObservationMismatch(observation),
        })
    }

    pub fn evidence_inventory(
        missing_observations: Vec<ObservationId>,
        missing_negative_controls: Vec<acacia_validation::NegativeControlId>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::EvidenceInventory(
                ScenarioEvidenceInventoryFailure::new(
                    missing_observations,
                    missing_negative_controls,
                )?,
            ),
        })
    }

    pub fn negative_control(
        control_id: NegativeControlId,
        mutation_id: MutationId,
        outcome: MutationOutcome,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::NegativeControl(ScenarioNegativeControlFailure::new(
                control_id,
                mutation_id,
                outcome,
            )?),
        })
    }

    pub fn adapter(
        adapter: ScenarioAdapter,
        phase: ScenarioAdapterFailurePhase,
        diagnostic: impl Into<String>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::Adapter {
                adapter,
                phase,
                diagnostic: validate_diagnostic(diagnostic)?,
            },
        })
    }

    pub fn capability(
        decision: CapabilityDecisionEvidence,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if decision.status() == CapabilityPreflightStatus::Available {
            return Err(ScenarioFailureConstructionError::AvailableCapability);
        }
        Ok(Self {
            detail: ScenarioFailureDetail::Capability(decision),
        })
    }

    pub fn process_exited(
        process_name: impl Into<String>,
        exit_status: ExitStatus,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if exit_status.success() {
            return Err(ScenarioFailureConstructionError::SuccessfulProcessExit);
        }
        Ok(Self {
            detail: ScenarioFailureDetail::Process {
                process_name: validate_process_name(process_name)?,
                outcome: ProcessFailureOutcome::Exited(ProcessExitTerminal::capture(exit_status)),
            },
        })
    }

    pub fn process_timeout(
        process_name: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if timeout.is_zero() {
            return Err(ScenarioFailureConstructionError::ZeroProcessTimeout);
        }
        Ok(Self {
            detail: ScenarioFailureDetail::Process {
                process_name: validate_process_name(process_name)?,
                outcome: ProcessFailureOutcome::TimedOut(timeout),
            },
        })
    }

    pub fn artifact_capture(
        artifact_id: ScenarioArtifactId,
        diagnostic: impl Into<String>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::Artifact {
                artifact_id,
                detail: ArtifactFailureDetail::Capture {
                    diagnostic: validate_diagnostic(diagnostic)?,
                },
            },
        })
    }

    #[must_use]
    pub fn artifact_missing(artifact_id: ScenarioArtifactId) -> Self {
        Self {
            detail: ScenarioFailureDetail::Artifact {
                artifact_id,
                detail: ArtifactFailureDetail::Missing,
            },
        }
    }

    pub fn artifact_digest_mismatch(
        artifact_id: ScenarioArtifactId,
        expected: EvidenceDigest,
        actual: EvidenceDigest,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if expected == actual {
            return Err(ScenarioFailureConstructionError::EqualArtifactDigests);
        }
        Ok(Self {
            detail: ScenarioFailureDetail::Artifact {
                artifact_id,
                detail: ArtifactFailureDetail::DigestMismatch { expected, actual },
            },
        })
    }

    pub fn artifact_publication(
        artifact_id: ScenarioArtifactId,
        diagnostic: impl Into<String>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::Artifact {
                artifact_id,
                detail: ArtifactFailureDetail::Publication {
                    diagnostic: validate_diagnostic(diagnostic)?,
                },
            },
        })
    }

    pub fn teardown(
        failure: ScenarioTeardownFailure,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        validate_teardown_failure(&failure)?;
        Ok(Self {
            detail: ScenarioFailureDetail::Teardown(failure),
        })
    }

    pub fn harness_contract(
        code: HarnessContractCode,
        diagnostic: impl Into<String>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        Ok(Self {
            detail: ScenarioFailureDetail::HarnessContract {
                code,
                diagnostic: validate_diagnostic(diagnostic)?,
            },
        })
    }

    #[must_use]
    pub const fn category(&self) -> ScenarioFailureCategory {
        match &self.detail {
            ScenarioFailureDetail::Hook { .. } => ScenarioFailureCategory::Hook,
            ScenarioFailureDetail::Step { .. } => ScenarioFailureCategory::Step,
            ScenarioFailureDetail::FixtureBinding { .. } => ScenarioFailureCategory::FixtureBinding,
            ScenarioFailureDetail::ObservationSet(ObservationSetError::Inventory { .. }) => {
                ScenarioFailureCategory::ObservationInventory
            }
            ScenarioFailureDetail::ObservationSet(_) => {
                ScenarioFailureCategory::ObservationContract
            }
            ScenarioFailureDetail::ObservationMismatch(_) => {
                ScenarioFailureCategory::ObservationMismatch
            }
            ScenarioFailureDetail::EvidenceInventory(_) => {
                ScenarioFailureCategory::EvidenceInventory
            }
            ScenarioFailureDetail::NegativeControl(_) => ScenarioFailureCategory::NegativeControl,
            ScenarioFailureDetail::Adapter { .. } => ScenarioFailureCategory::Adapter,
            ScenarioFailureDetail::Capability(_) => ScenarioFailureCategory::Capability,
            ScenarioFailureDetail::Process { .. } => ScenarioFailureCategory::Process,
            ScenarioFailureDetail::Artifact { .. } => ScenarioFailureCategory::Artifact,
            ScenarioFailureDetail::Teardown(_) => ScenarioFailureCategory::Teardown,
            ScenarioFailureDetail::HarnessContract { .. } => {
                ScenarioFailureCategory::HarnessContract
            }
        }
    }

    #[must_use]
    pub fn view(&self) -> ScenarioFailureView<'_> {
        match &self.detail {
            ScenarioFailureDetail::Hook {
                phase,
                error_kind,
                diagnostic,
            } => ScenarioFailureView::Hook {
                phase: *phase,
                error_kind: *error_kind,
                diagnostic,
            },
            ScenarioFailureDetail::Step {
                phase,
                kind,
                source_line,
                text,
                error_kind,
                diagnostic,
            } => ScenarioFailureView::Step {
                phase: *phase,
                kind: *kind,
                source_line: *source_line,
                text,
                error_kind: *error_kind,
                diagnostic,
            },
            ScenarioFailureDetail::FixtureBinding {
                expected,
                observed_source_kind,
                observed_name,
                observed_digest,
            } => ScenarioFailureView::FixtureBinding {
                expected,
                observed_source_kind: *observed_source_kind,
                observed_name,
                observed_digest: observed_digest.as_ref(),
            },
            ScenarioFailureDetail::ObservationSet(error) => {
                ScenarioFailureView::ObservationSet(error)
            }
            ScenarioFailureDetail::ObservationMismatch(observation) => {
                ScenarioFailureView::ObservationMismatch(observation)
            }
            ScenarioFailureDetail::EvidenceInventory(inventory) => {
                ScenarioFailureView::EvidenceInventory(inventory)
            }
            ScenarioFailureDetail::NegativeControl(control) => {
                ScenarioFailureView::NegativeControl(control)
            }
            ScenarioFailureDetail::Adapter {
                adapter,
                phase,
                diagnostic,
            } => ScenarioFailureView::Adapter {
                adapter: *adapter,
                phase: *phase,
                diagnostic,
            },
            ScenarioFailureDetail::Capability(decision) => {
                ScenarioFailureView::Capability(decision)
            }
            ScenarioFailureDetail::Process {
                process_name,
                outcome,
            } => ScenarioFailureView::Process {
                process_name,
                outcome: match outcome {
                    ProcessFailureOutcome::Exited(status) => {
                        ProcessFailureOutcomeView::Exited(*status)
                    }
                    ProcessFailureOutcome::TimedOut(timeout) => {
                        ProcessFailureOutcomeView::TimedOut(*timeout)
                    }
                },
            },
            ScenarioFailureDetail::Artifact {
                artifact_id,
                detail,
            } => {
                let (kind, expected_digest, actual_digest, diagnostic) = match detail {
                    ArtifactFailureDetail::Capture { diagnostic } => (
                        ScenarioArtifactFailureKind::Capture,
                        None,
                        None,
                        Some(diagnostic.as_str()),
                    ),
                    ArtifactFailureDetail::DigestMismatch { expected, actual } => (
                        ScenarioArtifactFailureKind::DigestMismatch,
                        Some(expected),
                        Some(actual),
                        None,
                    ),
                    ArtifactFailureDetail::Missing => {
                        (ScenarioArtifactFailureKind::Missing, None, None, None)
                    }
                    ArtifactFailureDetail::Publication { diagnostic } => (
                        ScenarioArtifactFailureKind::Publication,
                        None,
                        None,
                        Some(diagnostic.as_str()),
                    ),
                };
                ScenarioFailureView::Artifact {
                    artifact_id,
                    kind,
                    expected_digest,
                    actual_digest,
                    diagnostic,
                }
            }
            ScenarioFailureDetail::Teardown(failure) => ScenarioFailureView::Teardown(failure),
            ScenarioFailureDetail::HarnessContract { code, diagnostic } => {
                ScenarioFailureView::HarnessContract { code, diagnostic }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioFailureConstructionError {
    EmptyObservationInventory,
    NonCanonicalObservationInventory,
    ContradictoryObservationSetError,
    InvalidRelationalCycle,
    MatchingObservation,
    AvailableCapability,
    EmptyProcessName,
    SuccessfulProcessExit,
    ZeroProcessTimeout,
    EmptyDiagnostic,
    EmptyStepText,
    EmptyFixtureName,
    MatchingFixtureBinding,
    EmptyTeardownFailure,
    EqualArtifactDigests,
    EmptyEvidenceInventory,
    NonCanonicalEvidenceInventory,
    CaughtNegativeControl,
}
