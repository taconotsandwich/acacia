mod codec;

use std::{error::Error, fmt};

use acacia_rhi::{ShaderEntryPointId, ShaderStage, ShaderStages};

pub use codec::decode_wgpu_backend_abi;
#[cfg(any(feature = "authoring", test))]
pub use codec::encode_wgpu_backend_abi;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuAbiError {
    reason: String,
}

impl WgpuAbiError {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for WgpuAbiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl Error for WgpuAbiError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuBackendAbi {
    pub interface_digest: [u8; 32],
    pub entry_points: Vec<WgpuEntryPointAbi>,
    pub overrides: Vec<WgpuOverrideMap>,
    pub immediate_data_size: u32,
    pub immediate_stages: ShaderStages,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuEntryPointAbi {
    pub id: ShaderEntryPointId,
    pub stage: ShaderStage,
    pub emitted_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuOverrideMap {
    pub logical_id: u32,
    pub emitted_name: String,
}
