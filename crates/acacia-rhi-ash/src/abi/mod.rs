mod codec;
mod reflection;
pub use reflection::VulkanShaderReflection;

use std::{error::Error, fmt};

use acacia_rhi::{PipelineConstant, ShaderAbi};

pub use codec::decode_ash_backend_abi;
#[cfg(any(feature = "authoring", test))]
pub use codec::encode_ash_backend_abi;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AshAbiError {
    reason: String,
}

impl AshAbiError {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for AshAbiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl Error for AshAbiError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VulkanTarget {
    /// The Vulkan API version the artifact targets, as (major, minor, patch).
    pub api_version: [u16; 3],
    /// The SPIR-V language version the payload was emitted at, as (major, minor).
    pub spirv_version: [u16; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VulkanBindingMap {
    pub group: u32,
    pub binding: u32,
    pub descriptor_set: u32,
    pub descriptor_binding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VulkanSizedBinding {
    pub group: u32,
    pub binding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VulkanBufferBindingRequirement {
    pub group: u32,
    pub binding: u32,
    pub minimum_size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VulkanEntryPointExtension {
    pub workgroup_size: Option<[u32; 3]>,
    pub workgroup_memory_size: u32,
    pub push_constant_size: Option<u32>,
    pub bindings: Vec<VulkanBindingMap>,
    pub sized_bindings: Vec<VulkanSizedBinding>,
    pub buffer_binding_requirements: Vec<VulkanBufferBindingRequirement>,
    /// Logical constants already specialized into this SPIR-V module. Pipeline creation must
    /// still be given the same values, so a backend swap cannot silently change a recipe.
    pub baked_constants: Vec<PipelineConstant>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AshBackendAbi {
    pub target: VulkanTarget,
    pub shader: ShaderAbi<VulkanEntryPointExtension>,
    pub reflection: VulkanShaderReflection,
}
