mod codec;

use std::{error::Error, fmt};

use acacia_rhi::{PipelineConstant, ShaderAbi};

pub use codec::decode_metal_backend_abi;
#[cfg(any(feature = "authoring", test))]
pub use codec::encode_metal_backend_abi;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetalAbiError {
    reason: String,
}

impl MetalAbiError {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for MetalAbiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl Error for MetalAbiError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MetalTargetPlatform {
    MacOs = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MetalTargetEnvironment {
    Native = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetalTarget {
    pub platform: MetalTargetPlatform,
    pub environment: MetalTargetEnvironment,
    pub minimum_os_version: [u16; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MetalBindingMap {
    pub group: u32,
    pub binding: u32,
    pub buffer: Option<u16>,
    pub texture: Option<u16>,
    pub sampler: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MetalSizedBinding {
    pub group: u32,
    pub binding: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MetalBufferBindingRequirement {
    pub group: u32,
    pub binding: u32,
    pub minimum_size: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetalEntryPointExtension {
    pub logical_entry_point: String,
    pub workgroup_size: Option<[u32; 3]>,
    pub workgroup_memory_size: u32,
    pub threadgroup_memory_lengths: Vec<u32>,
    pub immediate_data_size: Option<u32>,
    pub sizes_buffer_slot: Option<u16>,
    pub immediates_buffer_slot: Option<u16>,
    pub bindings: Vec<MetalBindingMap>,
    /// The bindings behind the members of the translation unit's buffer-sizes
    /// struct, in member order. Every entry point that reads an array length
    /// receives the whole struct, so this also lists arrays only other entry
    /// points bind; their members are written as zero.
    pub sized_bindings: Vec<MetalSizedBinding>,
    pub buffer_binding_requirements: Vec<MetalBufferBindingRequirement>,
    pub function_constant_ids: Vec<u32>,
    /// Logical constants already specialized into this metallib symbol.
    /// Pipeline creation must still provide the same values so a backend swap
    /// cannot silently change a recipe's semantics.
    pub baked_constants: Vec<PipelineConstant>,
}

impl MetalEntryPointExtension {
    /// Whether this entry point reads the resource at `(group, binding)`.
    pub fn binds(&self, group: u32, binding: u32) -> bool {
        self.bindings
            .iter()
            .any(|mapping| mapping.group == group && mapping.binding == binding)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetalBackendAbi {
    pub target: MetalTarget,
    pub shader: ShaderAbi<MetalEntryPointExtension>,
}
