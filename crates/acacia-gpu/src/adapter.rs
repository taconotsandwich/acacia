use std::ffi::OsStr;

use acacia_rhi::{DeviceClass, SoftwareAdapterPolicy};

use crate::{GpuDevice, GpuError, GraphicsConfig};

pub const GPU_TEST_ADAPTER_ENV: &str = "ACACIA_GPU_TEST_ADAPTER";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "{} must be unset, 'hardware', or 'software', but was {:?}",
    GPU_TEST_ADAPTER_ENV,
    .value
)]
pub struct GpuAdapterPolicyParseError {
    value: String,
}

pub fn parse_gpu_adapter_policy(
    value: Option<&OsStr>,
) -> Result<SoftwareAdapterPolicy, GpuAdapterPolicyParseError> {
    match value {
        None => Ok(SoftwareAdapterPolicy::Forbid),
        Some(value) if value == OsStr::new("hardware") => Ok(SoftwareAdapterPolicy::Forbid),
        Some(value) if value == OsStr::new("software") => Ok(SoftwareAdapterPolicy::Require),
        Some(value) => Err(GpuAdapterPolicyParseError {
            value: value.to_string_lossy().into_owned(),
        }),
    }
}

pub fn gpu_adapter_policy() -> Result<SoftwareAdapterPolicy, GpuAdapterPolicyParseError> {
    parse_gpu_adapter_policy(std::env::var_os(GPU_TEST_ADAPTER_ENV).as_deref())
}

pub fn graphics_config_from_adapter_env() -> Result<GraphicsConfig, GpuError> {
    let mut config = GraphicsConfig::default();
    let policy =
        gpu_adapter_policy().map_err(|error| GpuError::AdapterPolicy(error.to_string()))?;
    config.adapter.software = policy;
    Ok(config)
}

pub fn validate_gpu_adapter_with_env(device: GpuDevice) -> Result<GpuDevice, GpuError> {
    let policy =
        gpu_adapter_policy().map_err(|error| GpuError::AdapterPolicy(error.to_string()))?;
    validate_gpu_adapter(device, policy)
}

pub fn validate_gpu_adapter(
    device: GpuDevice,
    policy: SoftwareAdapterPolicy,
) -> Result<GpuDevice, GpuError> {
    let selected = device.adapter_info().device_class;
    let valid = match policy {
        SoftwareAdapterPolicy::Forbid => selected != DeviceClass::Software,
        SoftwareAdapterPolicy::Require => selected == DeviceClass::Software,
    };
    if valid {
        return Ok(device);
    }
    let expected = expected_adapter(policy);
    Err(GpuError::AdapterPolicy(format!(
        "{GPU_TEST_ADAPTER_ENV}={expected} selected adapter '{}' with class {selected:?}",
        device.adapter_info().name
    )))
}

fn expected_adapter(policy: SoftwareAdapterPolicy) -> &'static str {
    match policy {
        SoftwareAdapterPolicy::Forbid => "hardware",
        SoftwareAdapterPolicy::Require => "software",
    }
}
