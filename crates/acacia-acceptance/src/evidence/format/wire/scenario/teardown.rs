use serde::{Deserialize, Serialize};

use crate::{ScenarioTeardownEvidence, ScenarioTeardownNotStartedKind};

use super::super::{capability::WireCapabilityDecision, scalar::WireScalarError};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence::format::wire) struct WireTeardownObservation {
    pub(in crate::evidence::format::wire) resource: String,
    pub(in crate::evidence::format::wire) detail: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence::format::wire) struct WireTeardownFailure {
    pub(in crate::evidence::format::wire) resource: String,
    pub(in crate::evidence::format::wire) message: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence::format::wire) struct WireTeardownPhase {
    pub(in crate::evidence::format::wire) phase: String,
    pub(in crate::evidence::format::wire) observations: Vec<WireTeardownObservation>,
    pub(in crate::evidence::format::wire) failures: Vec<WireTeardownFailure>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::evidence::format::wire) enum WireTeardownNotStartedReason {
    CapabilityUnavailable,
    CapabilityFailed,
    HarnessFailed,
    Disputed,
    Manual,
}

impl From<ScenarioTeardownNotStartedKind> for WireTeardownNotStartedReason {
    fn from(value: ScenarioTeardownNotStartedKind) -> Self {
        match value {
            ScenarioTeardownNotStartedKind::CapabilityUnavailable => Self::CapabilityUnavailable,
            ScenarioTeardownNotStartedKind::CapabilityFailed => Self::CapabilityFailed,
            ScenarioTeardownNotStartedKind::HarnessFailed => Self::HarnessFailed,
            ScenarioTeardownNotStartedKind::Disputed => Self::Disputed,
            ScenarioTeardownNotStartedKind::Manual => Self::Manual,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
pub(in crate::evidence::format::wire) enum WireTeardown {
    Completed {
        phases: Vec<WireTeardownPhase>,
    },
    NotStarted {
        reason: WireTeardownNotStartedReason,
        capability_decisions: Vec<WireCapabilityDecision>,
    },
}

impl WireTeardown {
    pub(super) fn from_evidence(value: &ScenarioTeardownEvidence) -> Result<Self, WireScalarError> {
        Ok(match value {
            ScenarioTeardownEvidence::Completed(report) => Self::Completed {
                phases: report
                    .phases()
                    .iter()
                    .map(|phase| WireTeardownPhase {
                        phase: phase.phase.as_str().to_owned(),
                        observations: phase
                            .observations
                            .iter()
                            .map(|observation| WireTeardownObservation {
                                resource: observation.resource.clone(),
                                detail: observation.detail.clone(),
                            })
                            .collect(),
                        failures: phase
                            .failures
                            .iter()
                            .map(|failure| WireTeardownFailure {
                                resource: failure.resource.clone(),
                                message: failure.message.clone(),
                            })
                            .collect(),
                    })
                    .collect(),
            },
            ScenarioTeardownEvidence::NotStarted(value) => Self::NotStarted {
                reason: value.kind().into(),
                capability_decisions: value
                    .capability_decisions()
                    .iter()
                    .map(WireCapabilityDecision::from_evidence)
                    .collect::<Result<_, _>>()?,
            },
        })
    }

    pub(super) fn is_completed_success(&self) -> bool {
        matches!(
            self,
            Self::Completed { phases }
                if phases.iter().all(|phase| phase.failures.is_empty())
        )
    }

    pub(super) fn has_completed_failure(&self) -> bool {
        matches!(
            self,
            Self::Completed { phases }
                if phases.iter().any(|phase| !phase.failures.is_empty())
        )
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Completed { phases } => {
                let expected = [
                    "exit-play",
                    "terminate-process-trees",
                    "reap-processes",
                    "close-adapters",
                    "remove-workspace",
                ];
                if phases.iter().map(|phase| phase.phase.as_str()).ne(expected) {
                    return Err(
                        "teardown phases are missing, duplicated, or out of order".to_owned()
                    );
                }
                for phase in phases {
                    for observation in &phase.observations {
                        require_nonblank(&observation.resource, "teardown observation resource")?;
                        require_nonblank(&observation.detail, "teardown observation detail")?;
                    }
                    for failure in &phase.failures {
                        require_nonblank(&failure.resource, "teardown failure resource")?;
                        require_nonblank(&failure.message, "teardown failure message")?;
                    }
                }
            }
            Self::NotStarted {
                capability_decisions,
                ..
            } => {
                for decision in capability_decisions {
                    decision.validate()?;
                }
                if !capability_decisions
                    .windows(2)
                    .all(|pair| pair[0].capability < pair[1].capability)
                {
                    return Err("teardown capability decisions must be strictly ordered".to_owned());
                }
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
