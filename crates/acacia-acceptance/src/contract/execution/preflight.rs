mod lease;

use std::{collections::BTreeMap, ffi::OsString, fmt};

use super::RunnerCapability;
use crate::contract::ScenarioCapability;

pub use lease::{CapabilityProbeFacts, CapabilityProbeLease};

#[derive(Clone, Debug, Eq, PartialEq)]
enum RegisteredCapabilityProbe {
    Available(CapabilityProbeLease),
    Unavailable { probe_id: String, reason: String },
    Failed { probe_id: String, reason: String },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CapabilityProbeRegistry {
    probes: BTreeMap<ScenarioCapability, RegisteredCapabilityProbe>,
}

impl CapabilityProbeRegistry {
    pub fn register_available(&mut self, lease: CapabilityProbeLease) -> Result<(), String> {
        self.insert(
            lease.capability(),
            RegisteredCapabilityProbe::Available(lease),
        )
    }

    pub fn register_unavailable(
        &mut self,
        capability: ScenarioCapability,
        probe_id: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<(), String> {
        let (probe_id, reason) = validated_probe_issue(probe_id, reason)?;
        self.insert(
            capability,
            RegisteredCapabilityProbe::Unavailable { probe_id, reason },
        )
    }

    pub fn register_failed(
        &mut self,
        capability: ScenarioCapability,
        probe_id: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<(), String> {
        let (probe_id, reason) = validated_probe_issue(probe_id, reason)?;
        self.insert(
            capability,
            RegisteredCapabilityProbe::Failed { probe_id, reason },
        )
    }

    fn insert(
        &mut self,
        capability: ScenarioCapability,
        probe: RegisteredCapabilityProbe,
    ) -> Result<(), String> {
        if self.probes.contains_key(&capability) {
            return Err(format!(
                "capability `{}` has more than one probe result",
                capability.as_str()
            ));
        }
        self.probes.insert(capability, probe);
        Ok(())
    }
}

fn validated_probe_issue(
    probe_id: impl Into<String>,
    reason: impl Into<String>,
) -> Result<(String, String), String> {
    let probe_id = probe_id.into();
    let reason = reason.into();
    if probe_id.trim().is_empty() || reason.trim().is_empty() {
        return Err("capability probe ID and reason must not be empty".to_owned());
    }
    Ok((probe_id, reason))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityPreflightStatus {
    Available,
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CapabilityPreflightReason {
    RunnerDeclarationMissing {
        environment_variable: &'static str,
        required_value: &'static str,
    },
    RunnerDeclarationMalformed {
        environment_variable: &'static str,
        required_value: &'static str,
        actual_value: String,
    },
    RunnerDeclarationNotUnicode {
        environment_variable: &'static str,
        required_value: &'static str,
    },
    ProbeResultMissing,
    ProbeUnavailable {
        probe_id: String,
        reason: String,
    },
    ProbeFailed {
        probe_id: String,
        reason: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CapabilityPreflightOutcome {
    Available {
        requirement: RunnerCapability,
        probe: CapabilityProbeLease,
    },
    Unavailable {
        requirement: RunnerCapability,
        reason: CapabilityPreflightReason,
    },
    Failed {
        requirement: RunnerCapability,
        reason: CapabilityPreflightReason,
    },
}

impl CapabilityPreflightOutcome {
    #[must_use]
    pub const fn status(&self) -> CapabilityPreflightStatus {
        match self {
            Self::Available { .. } => CapabilityPreflightStatus::Available,
            Self::Unavailable { .. } => CapabilityPreflightStatus::Unavailable,
            Self::Failed { .. } => CapabilityPreflightStatus::Failed,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityPreflightSummary {
    status: CapabilityPreflightStatus,
    outcomes: Vec<CapabilityPreflightOutcome>,
}

impl CapabilityPreflightSummary {
    fn new(outcomes: Vec<CapabilityPreflightOutcome>) -> Self {
        let status = if outcomes
            .iter()
            .any(|outcome| outcome.status() == CapabilityPreflightStatus::Failed)
        {
            CapabilityPreflightStatus::Failed
        } else if outcomes
            .iter()
            .any(|outcome| outcome.status() == CapabilityPreflightStatus::Unavailable)
        {
            CapabilityPreflightStatus::Unavailable
        } else {
            CapabilityPreflightStatus::Available
        };
        Self { status, outcomes }
    }

    #[must_use]
    pub const fn status(&self) -> CapabilityPreflightStatus {
        self.status
    }

    #[must_use]
    pub fn outcomes(&self) -> &[CapabilityPreflightOutcome] {
        &self.outcomes
    }

    #[must_use]
    pub const fn qualifies_execution(&self) -> bool {
        matches!(self.status, CapabilityPreflightStatus::Available)
    }

    pub fn require_available(self) -> Result<Self, CapabilityPreflightError> {
        if self.qualifies_execution() {
            Ok(self)
        } else {
            Err(CapabilityPreflightError { summary: self })
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityPreflightError {
    summary: CapabilityPreflightSummary,
}

impl CapabilityPreflightError {
    #[must_use]
    pub const fn summary(&self) -> &CapabilityPreflightSummary {
        &self.summary
    }
}

impl fmt::Display for CapabilityPreflightError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "runner capability preflight is {:?}: {:?}",
            self.summary.status, self.summary.outcomes
        )
    }
}

impl std::error::Error for CapabilityPreflightError {}

pub fn preflight_runner_capability_environment(
    capabilities: &[RunnerCapability],
    probes: &CapabilityProbeRegistry,
) -> CapabilityPreflightSummary {
    preflight_runner_capability_values(capabilities, probes, |name| std::env::var_os(name))
}

pub fn validate_runner_capability_environment(
    capabilities: &[RunnerCapability],
) -> Result<CapabilityPreflightSummary, CapabilityPreflightError> {
    preflight_runner_capability_environment(capabilities, &CapabilityProbeRegistry::default())
        .require_available()
}

pub(crate) fn preflight_runner_capability_values(
    capabilities: &[RunnerCapability],
    probes: &CapabilityProbeRegistry,
    mut value: impl FnMut(&str) -> Option<OsString>,
) -> CapabilityPreflightSummary {
    let outcomes = capabilities
        .iter()
        .copied()
        .map(|requirement| {
            preflight_runner_capability(
                requirement,
                probes,
                value(requirement.environment_variable),
            )
        })
        .collect();
    CapabilityPreflightSummary::new(outcomes)
}

fn preflight_runner_capability(
    requirement: RunnerCapability,
    probes: &CapabilityProbeRegistry,
    declaration: Option<OsString>,
) -> CapabilityPreflightOutcome {
    let Some(declaration) = declaration else {
        return CapabilityPreflightOutcome::Unavailable {
            requirement,
            reason: CapabilityPreflightReason::RunnerDeclarationMissing {
                environment_variable: requirement.environment_variable,
                required_value: requirement.required_value,
            },
        };
    };
    let declaration = match declaration.into_string() {
        Ok(value) => value,
        Err(_) => {
            return CapabilityPreflightOutcome::Failed {
                requirement,
                reason: CapabilityPreflightReason::RunnerDeclarationNotUnicode {
                    environment_variable: requirement.environment_variable,
                    required_value: requirement.required_value,
                },
            };
        }
    };
    if declaration != requirement.required_value {
        return CapabilityPreflightOutcome::Failed {
            requirement,
            reason: CapabilityPreflightReason::RunnerDeclarationMalformed {
                environment_variable: requirement.environment_variable,
                required_value: requirement.required_value,
                actual_value: declaration,
            },
        };
    }
    match probes.probes.get(&requirement.capability) {
        Some(RegisteredCapabilityProbe::Available(probe)) => {
            CapabilityPreflightOutcome::Available {
                requirement,
                probe: probe.clone(),
            }
        }
        Some(RegisteredCapabilityProbe::Unavailable { probe_id, reason }) => {
            CapabilityPreflightOutcome::Unavailable {
                requirement,
                reason: CapabilityPreflightReason::ProbeUnavailable {
                    probe_id: probe_id.clone(),
                    reason: reason.clone(),
                },
            }
        }
        Some(RegisteredCapabilityProbe::Failed { probe_id, reason }) => {
            CapabilityPreflightOutcome::Failed {
                requirement,
                reason: CapabilityPreflightReason::ProbeFailed {
                    probe_id: probe_id.clone(),
                    reason: reason.clone(),
                },
            }
        }
        None => CapabilityPreflightOutcome::Failed {
            requirement,
            reason: CapabilityPreflightReason::ProbeResultMissing,
        },
    }
}

#[cfg(test)]
mod tests;
