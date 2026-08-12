use std::ffi::OsStr;
use std::mem::ManuallyDrop;
use std::sync::{Once, OnceLock};

use crate::{
    DeviceClass, GpuDevice, GpuError, GraphicsConfig, SelectionFailure, SelectionOutcome,
    SoftwareAdapterPolicy,
};

pub const REQUIRE_GPU_ENV: &str = "ACACIA_REQUIRE_GPU";
pub const GPU_TEST_ADAPTER_ENV: &str = "ACACIA_GPU_TEST_ADAPTER";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuRequirement {
    Optional,
    Required,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "{} must be unset, '0', or '1', but was {:?}",
    REQUIRE_GPU_ENV,
    .value
)]
pub struct GpuRequirementParseError {
    value: String,
}

pub fn parse_gpu_requirement(
    value: Option<&OsStr>,
) -> Result<GpuRequirement, GpuRequirementParseError> {
    match value {
        None => Ok(GpuRequirement::Optional),
        Some(value) if value == OsStr::new("0") => Ok(GpuRequirement::Optional),
        Some(value) if value == OsStr::new("1") => Ok(GpuRequirement::Required),
        Some(value) => Err(GpuRequirementParseError {
            value: value.to_string_lossy().into_owned(),
        }),
    }
}

#[must_use]
pub fn gpu_requirement() -> GpuRequirement {
    parse_gpu_requirement(std::env::var_os(REQUIRE_GPU_ENV).as_deref())
        .unwrap_or_else(|error| panic!("{error}"))
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "{} must be unset, 'hardware', or 'software', but was {:?}",
    GPU_TEST_ADAPTER_ENV,
    .value
)]
pub struct GpuTestAdapterParseError {
    value: String,
}

pub fn parse_gpu_test_adapter(
    value: Option<&OsStr>,
) -> Result<SoftwareAdapterPolicy, GpuTestAdapterParseError> {
    match value {
        None => Ok(SoftwareAdapterPolicy::Forbid),
        Some(value) if value == OsStr::new("hardware") => Ok(SoftwareAdapterPolicy::Forbid),
        Some(value) if value == OsStr::new("software") => Ok(SoftwareAdapterPolicy::Require),
        Some(value) => Err(GpuTestAdapterParseError {
            value: value.to_string_lossy().into_owned(),
        }),
    }
}

#[must_use]
pub fn gpu_test_adapter_policy() -> SoftwareAdapterPolicy {
    parse_gpu_test_adapter(std::env::var_os(GPU_TEST_ADAPTER_ENV).as_deref())
        .unwrap_or_else(|error| panic!("{error}"))
}

#[must_use]
pub fn gpu_test_graphics_config() -> GraphicsConfig {
    let mut config = GraphicsConfig::default();
    config.adapter.software = gpu_test_adapter_policy();
    config
}

pub fn validate_gpu_test_adapter(device: GpuDevice) -> Result<GpuDevice, GpuError> {
    let expected = gpu_test_adapter_policy();
    let selected = device.adapter_info().device_class;
    let valid = match expected {
        SoftwareAdapterPolicy::Forbid => selected != DeviceClass::Software,
        SoftwareAdapterPolicy::Require => selected == DeviceClass::Software,
    };
    if valid {
        return Ok(device);
    }
    let expected = match expected {
        SoftwareAdapterPolicy::Forbid => "hardware",
        SoftwareAdapterPolicy::Require => "software",
    };
    Err(GpuError::Command(format!(
        "{GPU_TEST_ADAPTER_ENV}={} selected adapter '{}' with class {selected:?}",
        expected,
        device.adapter_info().name
    )))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuProbeFailureClass {
    BackendUnavailable,
    AdapterEnumerationFailed,
    AdapterUnavailable,
    DeviceRequestFailed,
    InitializationFailed,
}

impl GpuProbeFailureClass {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BackendUnavailable => "backend-unavailable",
            Self::AdapterEnumerationFailed => "adapter-enumeration-failed",
            Self::AdapterUnavailable => "adapter-unavailable",
            Self::DeviceRequestFailed => "device-request-failed",
            Self::InitializationFailed => "initialization-failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuProbeFailure {
    pub class: GpuProbeFailureClass,
    pub message: String,
    pub backend_name: Option<String>,
    pub adapter_name: Option<String>,
}

impl GpuProbeFailure {
    #[must_use]
    pub fn new(class: GpuProbeFailureClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            backend_name: None,
            adapter_name: None,
        }
    }

    #[must_use]
    pub fn from_gpu_error(error: &GpuError) -> Self {
        match error {
            GpuError::NoAdapter(failure) => Self::from_selection_failure(failure),
            GpuError::InvalidBackend(_) => {
                Self::new(GpuProbeFailureClass::BackendUnavailable, error.to_string())
            }
            GpuError::Rhi(_) => {
                Self::new(GpuProbeFailureClass::DeviceRequestFailed, error.to_string())
            }
            _ => Self::new(
                GpuProbeFailureClass::InitializationFailed,
                error.to_string(),
            ),
        }
    }

    fn from_selection_failure(failure: &SelectionFailure) -> Self {
        let class = if failure
            .diagnostics
            .attempts
            .iter()
            .any(|attempt| matches!(attempt.outcome, SelectionOutcome::OpenFailed(_)))
        {
            GpuProbeFailureClass::DeviceRequestFailed
        } else if failure
            .diagnostics
            .attempts
            .iter()
            .any(|attempt| matches!(attempt.outcome, SelectionOutcome::EnumerationFailed(_)))
        {
            GpuProbeFailureClass::AdapterEnumerationFailed
        } else {
            GpuProbeFailureClass::AdapterUnavailable
        };
        let context = failure.diagnostics.attempts.iter().find(|attempt| {
            matches!(
                (class, &attempt.outcome),
                (
                    GpuProbeFailureClass::DeviceRequestFailed,
                    SelectionOutcome::OpenFailed(_)
                ) | (
                    GpuProbeFailureClass::AdapterEnumerationFailed,
                    SelectionOutcome::EnumerationFailed(_)
                )
            )
        });
        let context = context.or_else(|| failure.diagnostics.attempts.first());
        Self {
            class,
            message: failure.to_string(),
            backend_name: context.map(|attempt| attempt.backend.name.clone()),
            adapter_name: context
                .and_then(|attempt| attempt.adapter.as_ref())
                .map(|adapter| adapter.name.clone()),
        }
    }

    #[must_use]
    pub fn evidence_line(&self) -> String {
        format!(
            "gpu_probe outcome=unavailable class={} backend={:?} adapter={:?} message={:?}",
            self.class.as_str(),
            self.backend_name,
            self.adapter_name,
            self.message
        )
    }
}

impl From<GpuError> for GpuProbeFailure {
    fn from(error: GpuError) -> Self {
        Self::from_gpu_error(&error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuFacts {
    pub backend_id: u64,
    pub backend_name: String,
    pub adapter_backend_id: u64,
    pub adapter_index: u32,
    pub adapter_name: String,
    pub vendor_id: Option<u32>,
    pub device_id: Option<u32>,
    pub driver: Option<String>,
    pub device_class: String,
}

impl GpuFacts {
    #[must_use]
    pub fn from_device(device: &GpuDevice) -> Self {
        let adapter = device.adapter_info();
        Self {
            backend_id: device.backend().id.get(),
            backend_name: device.backend().name.clone(),
            adapter_backend_id: adapter.backend.get(),
            adapter_index: adapter.backend_adapter_index,
            adapter_name: adapter.name.clone(),
            vendor_id: adapter.vendor_id,
            device_id: adapter.device_id,
            driver: adapter.driver.clone(),
            device_class: format!("{:?}", adapter.device_class).to_ascii_lowercase(),
        }
    }

    #[must_use]
    pub fn evidence_line(&self) -> String {
        format!(
            "gpu_probe outcome=available backend_id={:#x} backend={:?} adapter_backend_id={:#x} adapter_index={} adapter={:?} vendor_id={:?} device_id={:?} driver={:?} device_class={}",
            self.backend_id,
            self.backend_name,
            self.adapter_backend_id,
            self.adapter_index,
            self.adapter_name,
            self.vendor_id,
            self.device_id,
            self.driver,
            self.device_class
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuProbeDisposition {
    Run,
    Skip,
    Fail,
}

#[must_use]
pub fn classify_probe<T>(
    requirement: GpuRequirement,
    result: &Result<T, GpuProbeFailure>,
) -> GpuProbeDisposition {
    match (requirement, result) {
        (_, Ok(_)) => GpuProbeDisposition::Run,
        (GpuRequirement::Optional, Err(_)) => GpuProbeDisposition::Skip,
        (GpuRequirement::Required, Err(_)) => GpuProbeDisposition::Fail,
    }
}

struct AvailableGpu {
    device: ManuallyDrop<GpuDevice>,
    facts: GpuFacts,
}

#[derive(Debug, Clone, Copy)]
pub enum GpuProbeEvidence<'a> {
    Available(&'a GpuFacts),
    Unavailable(&'a GpuProbeFailure),
}

static GPU: OnceLock<Result<AvailableGpu, GpuProbeFailure>> = OnceLock::new();
static REPORTED: Once = Once::new();

#[must_use]
pub fn try_init_gpu() -> Option<&'static GpuDevice> {
    let requirement = gpu_requirement();
    let result = GPU.get_or_init(|| {
        GpuDevice::new_with_config(&gpu_test_graphics_config())
            .and_then(validate_gpu_test_adapter)
            .map(|device| AvailableGpu {
                facts: GpuFacts::from_device(&device),
                device: ManuallyDrop::new(device),
            })
            .map_err(|error| GpuProbeFailure::from_gpu_error(&error))
    });
    REPORTED.call_once(|| report_probe(result));
    match classify_probe(requirement, result) {
        GpuProbeDisposition::Run => result.as_ref().ok().map(|available| &*available.device),
        GpuProbeDisposition::Skip => None,
        GpuProbeDisposition::Fail => {
            let Err(failure) = result else {
                unreachable!("a successful probe cannot have a fail disposition");
            };
            panic!(
                "{REQUIRE_GPU_ENV}=1 requires a usable GPU: {}",
                failure.evidence_line()
            )
        }
    }
}

#[must_use]
pub fn gpu_probe_evidence() -> Option<GpuProbeEvidence<'static>> {
    GPU.get().map(|result| match result {
        Ok(available) => GpuProbeEvidence::Available(&available.facts),
        Err(failure) => GpuProbeEvidence::Unavailable(failure),
    })
}

fn report_probe(result: &Result<AvailableGpu, GpuProbeFailure>) {
    match result {
        Ok(available) => eprintln!("{}", available.facts.evidence_line()),
        Err(failure) => eprintln!("{}", failure.evidence_line()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAILURE_CLASSES: [GpuProbeFailureClass; 5] = [
        GpuProbeFailureClass::BackendUnavailable,
        GpuProbeFailureClass::AdapterEnumerationFailed,
        GpuProbeFailureClass::AdapterUnavailable,
        GpuProbeFailureClass::DeviceRequestFailed,
        GpuProbeFailureClass::InitializationFailed,
    ];

    #[test]
    fn requirement_parser_accepts_only_explicit_boolean_values() {
        assert_eq!(
            parse_gpu_requirement(None).unwrap(),
            GpuRequirement::Optional
        );
        assert_eq!(
            parse_gpu_requirement(Some(OsStr::new("0"))).unwrap(),
            GpuRequirement::Optional
        );
        assert_eq!(
            parse_gpu_requirement(Some(OsStr::new("1"))).unwrap(),
            GpuRequirement::Required
        );
        assert!(parse_gpu_requirement(Some(OsStr::new("true"))).is_err());
        assert!(parse_gpu_requirement(Some(OsStr::new(""))).is_err());
    }

    #[test]
    fn adapter_parser_defaults_to_hardware_and_accepts_only_named_policies() {
        assert_eq!(
            parse_gpu_test_adapter(None).unwrap(),
            SoftwareAdapterPolicy::Forbid
        );
        assert_eq!(
            parse_gpu_test_adapter(Some(OsStr::new("hardware"))).unwrap(),
            SoftwareAdapterPolicy::Forbid
        );
        assert_eq!(
            parse_gpu_test_adapter(Some(OsStr::new("software"))).unwrap(),
            SoftwareAdapterPolicy::Require
        );
        assert!(parse_gpu_test_adapter(Some(OsStr::new("auto"))).is_err());
        assert!(parse_gpu_test_adapter(Some(OsStr::new(""))).is_err());
    }

    #[test]
    fn successful_probe_runs_in_optional_and_required_modes() {
        let result: Result<(), GpuProbeFailure> = Ok(());
        assert_eq!(
            classify_probe(GpuRequirement::Optional, &result),
            GpuProbeDisposition::Run
        );
        assert_eq!(
            classify_probe(GpuRequirement::Required, &result),
            GpuProbeDisposition::Run
        );
    }

    #[test]
    fn every_failure_class_skips_only_when_gpu_is_optional() {
        for class in FAILURE_CLASSES {
            let result: Result<(), GpuProbeFailure> =
                Err(GpuProbeFailure::new(class, "injected probe failure"));
            assert_eq!(
                classify_probe(GpuRequirement::Optional, &result),
                GpuProbeDisposition::Skip,
                "{class:?}"
            );
            assert_eq!(
                classify_probe(GpuRequirement::Required, &result),
                GpuProbeDisposition::Fail,
                "{class:?}"
            );
        }
    }

    #[test]
    fn gpu_error_categories_preserve_failure_meaning() {
        let no_adapter = GpuError::NoAdapter(SelectionFailure::default());
        assert_eq!(
            GpuProbeFailure::from_gpu_error(&no_adapter).class,
            GpuProbeFailureClass::AdapterUnavailable
        );

        let enumeration = selection_error(SelectionOutcome::EnumerationFailed(
            "injected enumeration failure".to_string(),
        ));
        assert_eq!(
            GpuProbeFailure::from_gpu_error(&enumeration).class,
            GpuProbeFailureClass::AdapterEnumerationFailed
        );

        let device_request = selection_error(SelectionOutcome::OpenFailed(
            "injected open failure".to_string(),
        ));
        assert_eq!(
            GpuProbeFailure::from_gpu_error(&device_request).class,
            GpuProbeFailureClass::DeviceRequestFailed
        );

        let invalid_backend = GpuError::InvalidBackend("bad backend".to_string());
        assert_eq!(
            GpuProbeFailure::from_gpu_error(&invalid_backend).class,
            GpuProbeFailureClass::BackendUnavailable
        );

        let initialization = GpuError::Command("bad initialization".to_string());
        assert_eq!(
            GpuProbeFailure::from_gpu_error(&initialization).class,
            GpuProbeFailureClass::InitializationFailed
        );
    }

    fn selection_error(outcome: SelectionOutcome) -> GpuError {
        GpuError::NoAdapter(SelectionFailure {
            diagnostics: crate::SelectionDiagnostics {
                attempts: vec![crate::SelectionAttempt {
                    backend: crate::LinkedBackend {
                        id: crate::BackendId::WGPU,
                        name: "wgpu".to_string(),
                    },
                    adapter: None,
                    outcome,
                }],
            },
        })
    }
}
