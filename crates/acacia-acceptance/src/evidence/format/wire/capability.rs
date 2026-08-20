mod containment;

use containment::validate_containment_facts;
pub(super) use containment::{WireProcessContainmentBackend, WireProcessContainmentGuarantee};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::{
    CapabilityDecision, CapabilityDecisionEvidence, CapabilityPreflightReason,
    CapabilityPreflightStatus, CapabilityProbeFacts,
};

use super::scalar::{
    usize_u64, utf8_path_text, WireCapability, WirePlatformTarget, WireScalarError,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum WireGpuDeviceClass {
    Integrated,
    Discrete,
    External,
    Virtual,
    Software,
    Other,
    Unknown,
}

impl From<acacia_gpu::DeviceClass> for WireGpuDeviceClass {
    fn from(value: acacia_gpu::DeviceClass) -> Self {
        match value {
            acacia_gpu::DeviceClass::Integrated => Self::Integrated,
            acacia_gpu::DeviceClass::Discrete => Self::Discrete,
            acacia_gpu::DeviceClass::External => Self::External,
            acacia_gpu::DeviceClass::Virtual => Self::Virtual,
            acacia_gpu::DeviceClass::Software => Self::Software,
            acacia_gpu::DeviceClass::Other => Self::Other,
            acacia_gpu::DeviceClass::Unknown => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireCapabilityFacts {
    Gpu {
        backend_id: u64,
        backend_name: String,
        adapter_backend_index: u32,
        adapter_name: String,
        device_class: WireGpuDeviceClass,
        vendor_id: Option<u32>,
        device_id: Option<u32>,
        driver: Option<String>,
        selection_attempt_count: u64,
    },
    UnixEditorHost {
        operating_system: String,
        architecture: String,
    },
    CompleteDescendantContainment {
        expected: WireProcessContainmentGuarantee,
        observed: Option<WireProcessContainmentGuarantee>,
        backend: WireProcessContainmentBackend,
        owner_identity: String,
    },
    NativeFfi {
        library_path: String,
        loaded_symbol: String,
        abi_marker: u32,
    },
    Dotnet {
        host_path: String,
        runtime_version: String,
    },
    Nativeaot {
        artifact_path: String,
        target_triple: String,
    },
    AndroidToolchain {
        sdk_root: String,
        ndk_root: String,
        rustc_path: String,
        target: String,
    },
    WebToolchain {
        rustc_path: String,
        target: String,
    },
    TargetDevice {
        target: WirePlatformTarget,
        runner: String,
        device_id: String,
    },
}

impl WireCapabilityFacts {
    fn from_facts(value: &CapabilityProbeFacts) -> Result<Self, WireScalarError> {
        Ok(match value {
            CapabilityProbeFacts::Gpu {
                backend_id,
                backend_name,
                adapter_backend_index,
                adapter_name,
                device_class,
                vendor_id,
                device_id,
                driver,
                selection_attempt_count,
            } => Self::Gpu {
                backend_id: *backend_id,
                backend_name: backend_name.clone(),
                adapter_backend_index: *adapter_backend_index,
                adapter_name: adapter_name.clone(),
                device_class: (*device_class).into(),
                vendor_id: *vendor_id,
                device_id: *device_id,
                driver: driver.clone(),
                selection_attempt_count: usize_u64(
                    *selection_attempt_count,
                    "GPU selection attempt count",
                )?,
            },
            CapabilityProbeFacts::UnixEditorHost {
                operating_system,
                architecture,
            } => Self::UnixEditorHost {
                operating_system: operating_system.clone(),
                architecture: architecture.clone(),
            },
            CapabilityProbeFacts::CompleteDescendantContainment(facts) => {
                Self::CompleteDescendantContainment {
                    expected: facts.expected().into(),
                    observed: facts.observed().map(Into::into),
                    backend: facts.backend().into(),
                    owner_identity: facts.owner_identity().to_owned(),
                }
            }
            CapabilityProbeFacts::NativeFfi {
                library_path,
                loaded_symbol,
                abi_marker,
            } => Self::NativeFfi {
                library_path: utf8_path_text(library_path, "native FFI library")?,
                loaded_symbol: loaded_symbol.clone(),
                abi_marker: *abi_marker,
            },
            CapabilityProbeFacts::Dotnet {
                host_path,
                runtime_version,
            } => Self::Dotnet {
                host_path: utf8_path_text(host_path, ".NET host")?,
                runtime_version: runtime_version.clone(),
            },
            CapabilityProbeFacts::Nativeaot {
                artifact_path,
                target_triple,
            } => Self::Nativeaot {
                artifact_path: utf8_path_text(artifact_path, "NativeAOT artifact")?,
                target_triple: target_triple.clone(),
            },
            CapabilityProbeFacts::AndroidToolchain {
                sdk_root,
                ndk_root,
                rustc_path,
                target,
            } => Self::AndroidToolchain {
                sdk_root: utf8_path_text(sdk_root, "Android SDK")?,
                ndk_root: utf8_path_text(ndk_root, "Android NDK")?,
                rustc_path: utf8_path_text(rustc_path, "Android rustc")?,
                target: target.clone(),
            },
            CapabilityProbeFacts::WebToolchain { rustc_path, target } => Self::WebToolchain {
                rustc_path: utf8_path_text(rustc_path, "Web rustc")?,
                target: target.clone(),
            },
            CapabilityProbeFacts::TargetDevice {
                target,
                runner,
                device_id,
            } => Self::TargetDevice {
                target: (*target).into(),
                runner: runner.clone(),
                device_id: device_id.clone(),
            },
        })
    }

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
                require_nonzero(*backend_id, "GPU backend ID")?;
                require_nonzero(*selection_attempt_count, "GPU selection attempt count")?;
                require_text(backend_name, "GPU backend name")?;
                require_text(adapter_name, "GPU adapter name")?;
                if let Some(driver) = driver {
                    require_text(driver, "GPU driver")?;
                }
            }
            Self::UnixEditorHost {
                operating_system,
                architecture,
            } => {
                require_text(operating_system, "Unix editor host operating system")?;
                require_text(architecture, "Unix editor host architecture")?;
            }
            Self::CompleteDescendantContainment {
                expected,
                observed,
                backend,
                owner_identity,
            } => validate_containment_facts(*expected, *observed, *backend, owner_identity)?,
            Self::NativeFfi {
                library_path,
                loaded_symbol,
                ..
            } => {
                require_text(library_path, "native FFI library path")?;
                require_absolute_path(library_path, "native FFI library path")?;
                require_text(loaded_symbol, "native FFI loaded symbol")?;
            }
            Self::Dotnet {
                host_path,
                runtime_version,
            } => {
                require_text(host_path, ".NET host path")?;
                require_absolute_path(host_path, ".NET host path")?;
                require_text(runtime_version, ".NET runtime version")?;
            }
            Self::Nativeaot {
                artifact_path,
                target_triple,
            } => {
                require_text(artifact_path, "NativeAOT artifact path")?;
                require_absolute_path(artifact_path, "NativeAOT artifact path")?;
                require_text(target_triple, "NativeAOT target triple")?;
            }
            Self::AndroidToolchain {
                sdk_root,
                ndk_root,
                rustc_path,
                target,
            } => {
                require_text(sdk_root, "Android SDK root")?;
                require_text(ndk_root, "Android NDK root")?;
                require_text(rustc_path, "Android rustc path")?;
                require_absolute_path(sdk_root, "Android SDK root")?;
                require_absolute_path(ndk_root, "Android NDK root")?;
                require_absolute_path(rustc_path, "Android rustc path")?;
                if target != "aarch64-linux-android" {
                    return Err("Android toolchain target is not aarch64-linux-android".to_owned());
                }
            }
            Self::WebToolchain { rustc_path, target } => {
                require_text(rustc_path, "Web rustc path")?;
                require_absolute_path(rustc_path, "Web rustc path")?;
                if target != "wasm32-unknown-unknown" {
                    return Err("Web toolchain target is not wasm32-unknown-unknown".to_owned());
                }
            }
            Self::TargetDevice {
                target,
                runner,
                device_id,
            } => {
                if !matches!(
                    target,
                    WirePlatformTarget::Windows
                        | WirePlatformTarget::Ios
                        | WirePlatformTarget::Android
                ) {
                    return Err("target-device facts name a non-device target".to_owned());
                }
                require_text(runner, "target-device runner")?;
                require_text(device_id, "target-device ID")?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireCapabilityReason {
    RunnerDeclarationMissing {
        environment_variable: String,
        required_value: String,
    },
    RunnerDeclarationMalformed {
        environment_variable: String,
        required_value: String,
        actual_value: String,
    },
    RunnerDeclarationNotUnicode {
        environment_variable: String,
        required_value: String,
    },
    ProbeResultMissing,
    ProbeUnavailable {
        probe_id: String,
        reason: String,
    },
    InsufficientGuarantee {
        probe_id: String,
        expected: WireProcessContainmentGuarantee,
        observed: Option<WireProcessContainmentGuarantee>,
        backend: WireProcessContainmentBackend,
        owner_identity: String,
    },
    ProbeFailed {
        probe_id: String,
        reason: String,
    },
}

impl WireCapabilityReason {
    fn from_reason(value: &CapabilityPreflightReason) -> Self {
        match value {
            CapabilityPreflightReason::RunnerDeclarationMissing {
                environment_variable,
                required_value,
            } => Self::RunnerDeclarationMissing {
                environment_variable: (*environment_variable).to_owned(),
                required_value: (*required_value).to_owned(),
            },
            CapabilityPreflightReason::RunnerDeclarationMalformed {
                environment_variable,
                required_value,
                actual_value,
            } => Self::RunnerDeclarationMalformed {
                environment_variable: (*environment_variable).to_owned(),
                required_value: (*required_value).to_owned(),
                actual_value: actual_value.clone(),
            },
            CapabilityPreflightReason::RunnerDeclarationNotUnicode {
                environment_variable,
                required_value,
            } => Self::RunnerDeclarationNotUnicode {
                environment_variable: (*environment_variable).to_owned(),
                required_value: (*required_value).to_owned(),
            },
            CapabilityPreflightReason::ProbeResultMissing => Self::ProbeResultMissing,
            CapabilityPreflightReason::ProbeUnavailable { probe_id, reason } => {
                Self::ProbeUnavailable {
                    probe_id: probe_id.clone(),
                    reason: reason.clone(),
                }
            }
            CapabilityPreflightReason::InsufficientGuarantee { probe_id, facts } => {
                Self::InsufficientGuarantee {
                    probe_id: probe_id.clone(),
                    expected: facts.expected().into(),
                    observed: facts.observed().map(Into::into),
                    backend: facts.backend().into(),
                    owner_identity: facts.owner_identity().to_owned(),
                }
            }
            CapabilityPreflightReason::ProbeFailed { probe_id, reason } => Self::ProbeFailed {
                probe_id: probe_id.clone(),
                reason: reason.clone(),
            },
        }
    }

    fn validate(&self) -> Result<(), String> {
        match self {
            Self::RunnerDeclarationMissing {
                environment_variable,
                required_value,
            }
            | Self::RunnerDeclarationNotUnicode {
                environment_variable,
                required_value,
            } => {
                require_text(environment_variable, "capability environment variable")?;
                require_text(required_value, "capability required value")?;
            }
            Self::RunnerDeclarationMalformed {
                environment_variable,
                required_value,
                actual_value,
            } => {
                require_text(environment_variable, "capability environment variable")?;
                require_text(required_value, "capability required value")?;
                if actual_value == required_value {
                    return Err(
                        "malformed capability declaration equals its required value".to_owned()
                    );
                }
            }
            Self::ProbeUnavailable { probe_id, reason }
            | Self::ProbeFailed { probe_id, reason } => {
                require_text(probe_id, "capability probe ID")?;
                require_text(reason, "capability probe reason")?;
            }
            Self::InsufficientGuarantee {
                probe_id,
                expected,
                observed,
                backend,
                owner_identity,
            } => {
                require_text(probe_id, "capability probe ID")?;
                validate_containment_facts(*expected, *observed, *backend, owner_identity)?;
                if *observed == Some(WireProcessContainmentGuarantee::CompleteDescendantTree) {
                    return Err("insufficient guarantee reports complete containment".to_owned());
                }
            }
            Self::ProbeResultMissing => {}
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireCapabilityResult {
    Available {
        probe_id: String,
        facts: WireCapabilityFacts,
    },
    Unavailable {
        reason: WireCapabilityReason,
    },
    Failed {
        reason: WireCapabilityReason,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireCapabilityDecision {
    pub(super) capability: WireCapability,
    pub(super) environment_variable: String,
    pub(super) required_value: String,
    pub(super) result: WireCapabilityResult,
}

impl WireCapabilityDecision {
    pub(super) fn from_evidence(
        value: &CapabilityDecisionEvidence,
    ) -> Result<Self, WireScalarError> {
        let requirement = value.requirement();
        let result = match value.decision() {
            CapabilityDecision::Available { probe_id, facts } => WireCapabilityResult::Available {
                probe_id: probe_id.clone(),
                facts: WireCapabilityFacts::from_facts(facts)?,
            },
            CapabilityDecision::Unavailable { reason } => WireCapabilityResult::Unavailable {
                reason: WireCapabilityReason::from_reason(reason),
            },
            CapabilityDecision::Failed { reason } => WireCapabilityResult::Failed {
                reason: WireCapabilityReason::from_reason(reason),
            },
        };
        Ok(Self {
            capability: requirement.capability.into(),
            environment_variable: requirement.environment_variable.to_owned(),
            required_value: requirement.required_value.to_owned(),
            result,
        })
    }

    pub(super) fn status(&self) -> CapabilityPreflightStatus {
        match &self.result {
            WireCapabilityResult::Available { .. } => CapabilityPreflightStatus::Available,
            WireCapabilityResult::Unavailable { .. } => CapabilityPreflightStatus::Unavailable,
            WireCapabilityResult::Failed { .. } => CapabilityPreflightStatus::Failed,
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        require_text(
            &self.environment_variable,
            "capability environment variable",
        )?;
        require_text(&self.required_value, "capability required value")?;
        let requirement = crate::contract::runner_capability(self.capability.to_domain());
        if self.environment_variable != requirement.environment_variable
            || self.required_value != requirement.required_value
        {
            return Err(
                "capability runner declaration differs from the canonical mapping".to_owned(),
            );
        }
        match &self.result {
            WireCapabilityResult::Available { probe_id, facts } => {
                require_text(probe_id, "capability probe ID")?;
                facts.validate()?;
                let facts_match = matches!(
                    (self.capability, facts),
                    (WireCapability::Gpu, WireCapabilityFacts::Gpu { .. })
                        | (
                            WireCapability::UnixEditorHost,
                            WireCapabilityFacts::UnixEditorHost { .. }
                        )
                        | (
                            WireCapability::CompleteDescendantContainment,
                            WireCapabilityFacts::CompleteDescendantContainment { .. }
                        )
                        | (
                            WireCapability::NativeFfi,
                            WireCapabilityFacts::NativeFfi { .. }
                        )
                        | (WireCapability::Dotnet, WireCapabilityFacts::Dotnet { .. })
                        | (
                            WireCapability::Nativeaot,
                            WireCapabilityFacts::Nativeaot { .. }
                        )
                        | (
                            WireCapability::AndroidToolchain,
                            WireCapabilityFacts::AndroidToolchain { .. }
                        )
                        | (
                            WireCapability::WebToolchain,
                            WireCapabilityFacts::WebToolchain { .. }
                        )
                        | (
                            WireCapability::TargetDevice,
                            WireCapabilityFacts::TargetDevice { .. }
                        )
                );
                if !facts_match {
                    return Err("capability facts describe a different capability".to_owned());
                }
            }
            WireCapabilityResult::Unavailable { reason } => {
                reason.validate()?;
                if matches!(reason, WireCapabilityReason::InsufficientGuarantee { .. })
                    && self.capability != WireCapability::CompleteDescendantContainment
                {
                    return Err(
                        "insufficient containment guarantee describes a different capability"
                            .to_owned(),
                    );
                }
                if !matches!(
                    reason,
                    WireCapabilityReason::RunnerDeclarationMissing { .. }
                        | WireCapabilityReason::ProbeUnavailable { .. }
                        | WireCapabilityReason::InsufficientGuarantee { .. }
                ) {
                    return Err("unavailable capability carries a failed-only reason".to_owned());
                }
            }
            WireCapabilityResult::Failed { reason } => {
                reason.validate()?;
                if !matches!(
                    reason,
                    WireCapabilityReason::RunnerDeclarationMalformed { .. }
                        | WireCapabilityReason::RunnerDeclarationNotUnicode { .. }
                        | WireCapabilityReason::ProbeResultMissing
                        | WireCapabilityReason::ProbeFailed { .. }
                ) {
                    return Err("failed capability carries an unavailable-only reason".to_owned());
                }
            }
        }
        match &self.result {
            WireCapabilityResult::Unavailable {
                reason:
                    WireCapabilityReason::RunnerDeclarationMissing {
                        environment_variable,
                        required_value,
                    },
            }
            | WireCapabilityResult::Failed {
                reason:
                    WireCapabilityReason::RunnerDeclarationNotUnicode {
                        environment_variable,
                        required_value,
                    },
            }
            | WireCapabilityResult::Failed {
                reason:
                    WireCapabilityReason::RunnerDeclarationMalformed {
                        environment_variable,
                        required_value,
                        ..
                    },
            } if environment_variable != &self.environment_variable
                || required_value != &self.required_value =>
            {
                return Err("capability reason differs from its runner declaration".to_owned());
            }
            WireCapabilityResult::Available { .. }
            | WireCapabilityResult::Unavailable { .. }
            | WireCapabilityResult::Failed { .. } => {}
        }
        Ok(())
    }
}

fn require_text(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.trim() != value {
        Err(format!("{field} must be nonempty trimmed text"))
    } else {
        Ok(())
    }
}

fn require_nonzero(value: u64, field: &str) -> Result<(), String> {
    if value == 0 {
        Err(format!("{field} must not be zero"))
    } else {
        Ok(())
    }
}

fn require_absolute_path(value: &str, field: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    let windows_unc = value.starts_with(r"\\") || value.starts_with("//");
    if Path::new(value).is_absolute() || windows_drive || windows_unc {
        Ok(())
    } else {
        Err(format!("{field} must be absolute"))
    }
}

#[cfg(test)]
#[path = "../../../tests/evidence/format/wire/capability/mod.rs"]
mod tests;
