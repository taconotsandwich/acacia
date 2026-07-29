use std::{
    any::Any,
    collections::BTreeMap,
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use super::RunnerCapability;
use crate::contract::{PlatformTarget, ScenarioCapability};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CapabilityProbeFacts {
    Gpu {
        backend_id: u64,
        backend_name: String,
        adapter_backend_index: u32,
        adapter_name: String,
        device_class: acacia_gpu::DeviceClass,
        vendor_id: Option<u32>,
        device_id: Option<u32>,
        driver: Option<String>,
        selection_attempt_count: usize,
    },
    NativeFfi {
        library_path: PathBuf,
        loaded_symbol: String,
        abi_marker: u32,
    },
    Dotnet {
        host_path: PathBuf,
        runtime_version: String,
    },
    Nativeaot {
        artifact_path: PathBuf,
        target_triple: String,
    },
    AndroidToolchain {
        sdk_root: PathBuf,
        ndk_root: PathBuf,
        java_home: PathBuf,
    },
    WebToolchain {
        rustc_path: PathBuf,
        target: String,
    },
    TargetDevice {
        target: PlatformTarget,
        runner: String,
        device_id: String,
    },
}

impl CapabilityProbeFacts {
    #[must_use]
    pub const fn capability(&self) -> ScenarioCapability {
        match self {
            Self::Gpu { .. } => ScenarioCapability::Gpu,
            Self::NativeFfi { .. } => ScenarioCapability::NativeFfi,
            Self::Dotnet { .. } => ScenarioCapability::Dotnet,
            Self::Nativeaot { .. } => ScenarioCapability::Nativeaot,
            Self::AndroidToolchain { .. } => ScenarioCapability::AndroidToolchain,
            Self::WebToolchain { .. } => ScenarioCapability::WebToolchain,
            Self::TargetDevice { .. } => ScenarioCapability::TargetDevice,
        }
    }

    #[allow(
        dead_code,
        reason = "called by concrete capability probes as they land"
    )]
    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Gpu {
                backend_id,
                backend_name,
                adapter_name,
                driver,
                selection_attempt_count,
                ..
            } => {
                if *backend_id == 0 {
                    return Err("GPU capability probe backend ID must not be zero".to_owned());
                }
                if *selection_attempt_count == 0 {
                    return Err(
                        "GPU capability probe must retain at least one selection attempt"
                            .to_owned(),
                    );
                }
                require_strings([backend_name, adapter_name])?;
                if let Some(driver) = driver {
                    require_strings([driver])?;
                }
                Ok(())
            }
            Self::NativeFfi {
                library_path,
                loaded_symbol,
                abi_marker,
            } => {
                require_absolute_paths([library_path.as_path()])?;
                require_strings([loaded_symbol])?;
                if *abi_marker != acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1 {
                    return Err(format!(
                        "native FFI capability probe ABI marker must be {:#010x}",
                        acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
                    ));
                }
                Ok(())
            }
            Self::Dotnet {
                host_path,
                runtime_version,
            } => {
                require_absolute_paths([host_path.as_path()])?;
                require_strings([runtime_version])
            }
            Self::Nativeaot {
                artifact_path,
                target_triple,
            } => {
                require_absolute_paths([artifact_path.as_path()])?;
                require_strings([target_triple])
            }
            Self::AndroidToolchain {
                sdk_root,
                ndk_root,
                java_home,
            } => require_absolute_paths([
                sdk_root.as_path(),
                ndk_root.as_path(),
                java_home.as_path(),
            ]),
            Self::WebToolchain { rustc_path, target } => {
                require_absolute_paths([rustc_path.as_path()])?;
                if target != "wasm32-unknown-unknown" {
                    return Err(
                        "web capability probe target must be `wasm32-unknown-unknown`".to_owned(),
                    );
                }
                Ok(())
            }
            Self::TargetDevice {
                target,
                runner,
                device_id,
            } => {
                if !matches!(
                    target,
                    PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android
                ) {
                    return Err(
                        "target-device probe must identify Windows, iOS, or Android".to_owned()
                    );
                }
                require_strings([runner, device_id])
            }
        }
    }
}

#[allow(
    dead_code,
    reason = "validates facts minted by concrete capability probes"
)]
fn require_strings<const N: usize>(values: [&String; N]) -> Result<(), String> {
    if values.iter().any(|value| value.trim().is_empty()) {
        Err("capability probe fact strings must not be empty".to_owned())
    } else {
        Ok(())
    }
}

#[allow(
    dead_code,
    reason = "validates facts minted by concrete capability probes"
)]
fn require_absolute_paths<const N: usize>(paths: [&Path; N]) -> Result<(), String> {
    if paths.iter().any(|path| !path.is_absolute()) {
        Err("capability probe fact paths must be absolute".to_owned())
    } else {
        Ok(())
    }
}

#[derive(Clone)]
pub struct CapabilityProbeLease {
    capability: ScenarioCapability,
    probe_id: String,
    facts: CapabilityProbeFacts,
    owner: Rc<dyn Any>,
}

impl CapabilityProbeLease {
    #[allow(
        dead_code,
        reason = "reserved for concrete crate-owned capability probes"
    )]
    pub(crate) fn from_probe<Owner: 'static>(
        capability: ScenarioCapability,
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: Owner,
    ) -> Result<Self, String> {
        let probe_id = probe_id.into();
        if probe_id.trim().is_empty() {
            return Err("capability probe ID must not be empty".to_owned());
        }
        facts.validate()?;
        if facts.capability() != capability {
            return Err(format!(
                "capability probe facts describe `{}`, not `{}`",
                facts.capability().as_str(),
                capability.as_str()
            ));
        }
        Ok(Self {
            capability,
            probe_id,
            facts,
            owner: Rc::new(owner),
        })
    }

    #[must_use]
    pub const fn capability(&self) -> ScenarioCapability {
        self.capability
    }

    #[must_use]
    pub fn probe_id(&self) -> &str {
        &self.probe_id
    }

    #[must_use]
    pub const fn facts(&self) -> &CapabilityProbeFacts {
        &self.facts
    }

    #[allow(
        dead_code,
        reason = "used by concrete adapters to retain their probed handle"
    )]
    pub(crate) fn owner<Owner: Any>(&self) -> Result<Rc<Owner>, String> {
        Rc::clone(&self.owner).downcast::<Owner>().map_err(|_| {
            format!(
                "capability probe `{}` lease owner has a different concrete type",
                self.probe_id
            )
        })
    }
}

impl fmt::Debug for CapabilityProbeLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CapabilityProbeLease")
            .field("capability", &self.capability)
            .field("probe_id", &self.probe_id)
            .field("facts", &self.facts)
            .field("lease_owners", &Rc::strong_count(&self.owner))
            .finish()
    }
}

impl PartialEq for CapabilityProbeLease {
    fn eq(&self, other: &Self) -> bool {
        self.capability == other.capability
            && self.probe_id == other.probe_id
            && self.facts == other.facts
            && Rc::ptr_eq(&self.owner, &other.owner)
    }
}

impl Eq for CapabilityProbeLease {}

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
