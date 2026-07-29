use crate::{CapabilityPreflightStatus, PlatformTarget, ScenarioCapability};

use super::super::{
    capability::{
        WireCapabilityDecision, WireCapabilityFacts, WireCapabilityReason, WireCapabilityResult,
        WireGpuDeviceClass,
    },
    scalar::{WireCapability, WirePlatformTarget},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationCapabilityFacts {
    Gpu {
        backend_id: u64,
        backend_name: String,
        adapter_backend_index: u32,
        adapter_name: String,
        device_class: acacia_gpu::DeviceClass,
        vendor_id: Option<u32>,
        device_id: Option<u32>,
        driver: Option<String>,
        selection_attempt_count: u64,
    },
    UnixEditorHost {
        operating_system: String,
        architecture: String,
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
        java_home: String,
    },
    WebToolchain {
        rustc_path: String,
        target: String,
    },
    TargetDevice {
        target: PlatformTarget,
        runner: String,
        device_id: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationCapabilityReason {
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
    ProbeFailed {
        probe_id: String,
        reason: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QualificationCapabilityResult {
    Available {
        probe_id: String,
        facts: QualificationCapabilityFacts,
    },
    Unavailable {
        reason: QualificationCapabilityReason,
    },
    Failed {
        reason: QualificationCapabilityReason,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct QualificationCapabilityDecision {
    pub(crate) capability: ScenarioCapability,
    pub(crate) environment_variable: String,
    pub(crate) required_value: String,
    pub(crate) status: CapabilityPreflightStatus,
    pub(crate) result: QualificationCapabilityResult,
}

pub(super) fn decision(value: &WireCapabilityDecision) -> QualificationCapabilityDecision {
    QualificationCapabilityDecision {
        capability: capability(value.capability),
        environment_variable: value.environment_variable.clone(),
        required_value: value.required_value.clone(),
        status: value.status(),
        result: result(&value.result),
    }
}

fn result(value: &WireCapabilityResult) -> QualificationCapabilityResult {
    match value {
        WireCapabilityResult::Available { probe_id, facts } => {
            QualificationCapabilityResult::Available {
                probe_id: probe_id.clone(),
                facts: capability_facts(facts),
            }
        }
        WireCapabilityResult::Unavailable { reason } => {
            QualificationCapabilityResult::Unavailable {
                reason: capability_reason(reason),
            }
        }
        WireCapabilityResult::Failed { reason } => QualificationCapabilityResult::Failed {
            reason: capability_reason(reason),
        },
    }
}

fn capability_facts(value: &WireCapabilityFacts) -> QualificationCapabilityFacts {
    match value {
        WireCapabilityFacts::Gpu {
            backend_id,
            backend_name,
            adapter_backend_index,
            adapter_name,
            device_class,
            vendor_id,
            device_id,
            driver,
            selection_attempt_count,
        } => QualificationCapabilityFacts::Gpu {
            backend_id: *backend_id,
            backend_name: backend_name.clone(),
            adapter_backend_index: *adapter_backend_index,
            adapter_name: adapter_name.clone(),
            device_class: device_class_to_domain(*device_class),
            vendor_id: *vendor_id,
            device_id: *device_id,
            driver: driver.clone(),
            selection_attempt_count: *selection_attempt_count,
        },
        WireCapabilityFacts::UnixEditorHost {
            operating_system,
            architecture,
        } => QualificationCapabilityFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        WireCapabilityFacts::NativeFfi {
            library_path,
            loaded_symbol,
            abi_marker,
        } => QualificationCapabilityFacts::NativeFfi {
            library_path: library_path.clone(),
            loaded_symbol: loaded_symbol.clone(),
            abi_marker: *abi_marker,
        },
        WireCapabilityFacts::Dotnet {
            host_path,
            runtime_version,
        } => QualificationCapabilityFacts::Dotnet {
            host_path: host_path.clone(),
            runtime_version: runtime_version.clone(),
        },
        WireCapabilityFacts::Nativeaot {
            artifact_path,
            target_triple,
        } => QualificationCapabilityFacts::Nativeaot {
            artifact_path: artifact_path.clone(),
            target_triple: target_triple.clone(),
        },
        WireCapabilityFacts::AndroidToolchain {
            sdk_root,
            ndk_root,
            java_home,
        } => QualificationCapabilityFacts::AndroidToolchain {
            sdk_root: sdk_root.clone(),
            ndk_root: ndk_root.clone(),
            java_home: java_home.clone(),
        },
        WireCapabilityFacts::WebToolchain { rustc_path, target } => {
            QualificationCapabilityFacts::WebToolchain {
                rustc_path: rustc_path.clone(),
                target: target.clone(),
            }
        }
        WireCapabilityFacts::TargetDevice {
            target,
            runner,
            device_id,
        } => QualificationCapabilityFacts::TargetDevice {
            target: platform_target(*target),
            runner: runner.clone(),
            device_id: device_id.clone(),
        },
    }
}

fn capability_reason(value: &WireCapabilityReason) -> QualificationCapabilityReason {
    match value {
        WireCapabilityReason::RunnerDeclarationMissing {
            environment_variable,
            required_value,
        } => QualificationCapabilityReason::RunnerDeclarationMissing {
            environment_variable: environment_variable.clone(),
            required_value: required_value.clone(),
        },
        WireCapabilityReason::RunnerDeclarationMalformed {
            environment_variable,
            required_value,
            actual_value,
        } => QualificationCapabilityReason::RunnerDeclarationMalformed {
            environment_variable: environment_variable.clone(),
            required_value: required_value.clone(),
            actual_value: actual_value.clone(),
        },
        WireCapabilityReason::RunnerDeclarationNotUnicode {
            environment_variable,
            required_value,
        } => QualificationCapabilityReason::RunnerDeclarationNotUnicode {
            environment_variable: environment_variable.clone(),
            required_value: required_value.clone(),
        },
        WireCapabilityReason::ProbeResultMissing => {
            QualificationCapabilityReason::ProbeResultMissing
        }
        WireCapabilityReason::ProbeUnavailable { probe_id, reason } => {
            QualificationCapabilityReason::ProbeUnavailable {
                probe_id: probe_id.clone(),
                reason: reason.clone(),
            }
        }
        WireCapabilityReason::ProbeFailed { probe_id, reason } => {
            QualificationCapabilityReason::ProbeFailed {
                probe_id: probe_id.clone(),
                reason: reason.clone(),
            }
        }
    }
}

pub(super) const fn capability(value: WireCapability) -> ScenarioCapability {
    match value {
        WireCapability::Gpu => ScenarioCapability::Gpu,
        WireCapability::UnixEditorHost => ScenarioCapability::UnixEditorHost,
        WireCapability::NativeFfi => ScenarioCapability::NativeFfi,
        WireCapability::Dotnet => ScenarioCapability::Dotnet,
        WireCapability::Nativeaot => ScenarioCapability::Nativeaot,
        WireCapability::AndroidToolchain => ScenarioCapability::AndroidToolchain,
        WireCapability::WebToolchain => ScenarioCapability::WebToolchain,
        WireCapability::TargetDevice => ScenarioCapability::TargetDevice,
    }
}

pub(super) const fn platform_target(value: WirePlatformTarget) -> PlatformTarget {
    match value {
        WirePlatformTarget::AndroidArm64 => PlatformTarget::AndroidArm64,
        WirePlatformTarget::WebWasm32 => PlatformTarget::WebWasm32,
        WirePlatformTarget::Windows => PlatformTarget::Windows,
        WirePlatformTarget::Ios => PlatformTarget::Ios,
        WirePlatformTarget::Android => PlatformTarget::Android,
    }
}

const fn device_class_to_domain(value: WireGpuDeviceClass) -> acacia_gpu::DeviceClass {
    match value {
        WireGpuDeviceClass::Integrated => acacia_gpu::DeviceClass::Integrated,
        WireGpuDeviceClass::Discrete => acacia_gpu::DeviceClass::Discrete,
        WireGpuDeviceClass::External => acacia_gpu::DeviceClass::External,
        WireGpuDeviceClass::Virtual => acacia_gpu::DeviceClass::Virtual,
        WireGpuDeviceClass::Software => acacia_gpu::DeviceClass::Software,
        WireGpuDeviceClass::Other => acacia_gpu::DeviceClass::Other,
        WireGpuDeviceClass::Unknown => acacia_gpu::DeviceClass::Unknown,
    }
}
