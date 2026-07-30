use crate::{
    CapabilityPreflightStatus, PlatformTarget, ProcessContainmentBackend,
    ProcessContainmentGuarantee, ScenarioCapability,
};

use super::super::{
    capability::{
        WireCapabilityDecision, WireCapabilityFacts, WireCapabilityReason, WireCapabilityResult,
        WireGpuDeviceClass, WireProcessContainmentBackend, WireProcessContainmentGuarantee,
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
    CompleteDescendantContainment {
        expected: ProcessContainmentGuarantee,
        observed: Option<ProcessContainmentGuarantee>,
        backend: ProcessContainmentBackend,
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
    InsufficientGuarantee {
        probe_id: String,
        expected: ProcessContainmentGuarantee,
        observed: Option<ProcessContainmentGuarantee>,
        backend: ProcessContainmentBackend,
        owner_identity: String,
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
        WireCapabilityFacts::CompleteDescendantContainment {
            expected,
            observed,
            backend,
            owner_identity,
        } => QualificationCapabilityFacts::CompleteDescendantContainment {
            expected: containment_guarantee(*expected),
            observed: observed.map(containment_guarantee),
            backend: containment_backend(*backend),
            owner_identity: owner_identity.clone(),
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
            rustc_path,
            target,
        } => QualificationCapabilityFacts::AndroidToolchain {
            sdk_root: sdk_root.clone(),
            ndk_root: ndk_root.clone(),
            rustc_path: rustc_path.clone(),
            target: target.clone(),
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
        WireCapabilityReason::InsufficientGuarantee {
            probe_id,
            expected,
            observed,
            backend,
            owner_identity,
        } => QualificationCapabilityReason::InsufficientGuarantee {
            probe_id: probe_id.clone(),
            expected: containment_guarantee(*expected),
            observed: observed.map(containment_guarantee),
            backend: containment_backend(*backend),
            owner_identity: owner_identity.clone(),
        },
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
        WireCapability::CompleteDescendantContainment => {
            ScenarioCapability::CompleteDescendantContainment
        }
        WireCapability::NativeFfi => ScenarioCapability::NativeFfi,
        WireCapability::Dotnet => ScenarioCapability::Dotnet,
        WireCapability::Nativeaot => ScenarioCapability::Nativeaot,
        WireCapability::AndroidToolchain => ScenarioCapability::AndroidToolchain,
        WireCapability::WebToolchain => ScenarioCapability::WebToolchain,
        WireCapability::TargetDevice => ScenarioCapability::TargetDevice,
    }
}

const fn containment_guarantee(
    value: WireProcessContainmentGuarantee,
) -> ProcessContainmentGuarantee {
    match value {
        WireProcessContainmentGuarantee::CompleteDescendantTree => {
            ProcessContainmentGuarantee::CompleteDescendantTree
        }
        WireProcessContainmentGuarantee::ProcessGroupOnly => {
            ProcessContainmentGuarantee::ProcessGroupOnly
        }
    }
}

const fn containment_backend(value: WireProcessContainmentBackend) -> ProcessContainmentBackend {
    match value {
        WireProcessContainmentBackend::WindowsJobObject => {
            ProcessContainmentBackend::WindowsJobObject
        }
        WireProcessContainmentBackend::UnixProcessGroup => {
            ProcessContainmentBackend::UnixProcessGroup
        }
        WireProcessContainmentBackend::Unsupported => ProcessContainmentBackend::Unsupported,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_projection_retains_the_exact_rust_target_inputs() {
        let facts = WireCapabilityFacts::AndroidToolchain {
            sdk_root: "/android/sdk".to_owned(),
            ndk_root: "/android/sdk/ndk/26.1".to_owned(),
            rustc_path: "/rust/bin/rustc".to_owned(),
            target: "aarch64-linux-android".to_owned(),
        };
        assert_eq!(
            capability_facts(&facts),
            QualificationCapabilityFacts::AndroidToolchain {
                sdk_root: "/android/sdk".to_owned(),
                ndk_root: "/android/sdk/ndk/26.1".to_owned(),
                rustc_path: "/rust/bin/rustc".to_owned(),
                target: "aarch64-linux-android".to_owned(),
            }
        );
    }

    #[test]
    fn containment_projection_retains_typed_guarantee_backend_and_owner() {
        let facts = WireCapabilityFacts::CompleteDescendantContainment {
            expected: WireProcessContainmentGuarantee::CompleteDescendantTree,
            observed: Some(WireProcessContainmentGuarantee::ProcessGroupOnly),
            backend: WireProcessContainmentBackend::UnixProcessGroup,
            owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
        };
        assert_eq!(
            capability_facts(&facts),
            QualificationCapabilityFacts::CompleteDescendantContainment {
                expected: ProcessContainmentGuarantee::CompleteDescendantTree,
                observed: Some(ProcessContainmentGuarantee::ProcessGroupOnly),
                backend: ProcessContainmentBackend::UnixProcessGroup,
                owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
            }
        );
    }

    #[test]
    fn insufficient_guarantee_projection_is_not_a_text_only_probe_reason() {
        let reason = WireCapabilityReason::InsufficientGuarantee {
            probe_id: "complete-descendant-containment".to_owned(),
            expected: WireProcessContainmentGuarantee::CompleteDescendantTree,
            observed: None,
            backend: WireProcessContainmentBackend::Unsupported,
            owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
        };
        assert_eq!(
            capability_reason(&reason),
            QualificationCapabilityReason::InsufficientGuarantee {
                probe_id: "complete-descendant-containment".to_owned(),
                expected: ProcessContainmentGuarantee::CompleteDescendantTree,
                observed: None,
                backend: ProcessContainmentBackend::Unsupported,
                owner_identity: "acacia-process-supervisor/process-containment".to_owned(),
            }
        );
    }
}
