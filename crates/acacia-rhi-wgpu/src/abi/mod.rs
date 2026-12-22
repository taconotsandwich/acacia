mod codec;

use std::{num::TryFromIntError, string::FromUtf8Error};

use acacia_rhi::{ShaderAbiCore, ShaderAbiValidationError, ShaderStages};

pub use codec::decode_wgpu_backend_abi;
#[cfg(any(feature = "authoring", test))]
pub use codec::encode_wgpu_backend_abi;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WgpuAbiError {
    #[error("wgpu ABI magic {actual:?} does not match expected {expected:?}")]
    InvalidMagic { actual: [u8; 4], expected: [u8; 4] },
    #[error("wgpu shader ABI: unsupported version {actual}; expected {expected}")]
    UnsupportedVersion { actual: u32, expected: u32 },
    #[error("wgpu ABI targets API {actual}, expected {expected}")]
    UnsupportedApiMajor { actual: u16, expected: u16 },
    #[error("wgpu ABI entry point ID ({namespace}, {local}) is zero")]
    ZeroEntryPointId { namespace: u64, local: u64 },
    #[error("unknown wgpu shader stage {value}")]
    UnknownShaderStage { value: u8 },
    #[error("wgpu ABI has unknown immediate stage bits {bits:#x}")]
    UnknownImmediateStageBits { bits: u8 },
    #[error("{remaining} trailing bytes after wgpu ABI")]
    TrailingBytes { remaining: usize },
    #[error("{0}")]
    InvalidShaderAbi(#[source] ShaderAbiValidationError),
    #[error("wgpu ABI overrides are not in canonical logical ID order ({previous} precedes {current})")]
    OverridesNotCanonicalOrder { previous: u32, current: u32 },
    #[error("wgpu ABI contains duplicate emitted name '{name}'")]
    DuplicateEmittedName { name: String },
    #[error("wgpu ABI {field} '{name}' is not a valid WGSL identifier")]
    InvalidWgslIdentifier { field: &'static str, name: String },
    #[error("wgpu ABI immediate-data size {size} is not aligned to {alignment}")]
    ImmediateDataMisaligned { size: u32, alignment: u32 },
    #[error("wgpu ABI immediate-data size {size} conflicts with stage mask {stages:?}")]
    ImmediateDataPresenceMismatch { size: u32, stages: ShaderStages },
    #[error("wgpu ABI immediate-data stages {immediate_stages:?} are not a subset of entry stages {present_stages:?}")]
    ImmediateDataStageNotPresent {
        immediate_stages: ShaderStages,
        present_stages: ShaderStages,
    },
    #[error("wgpu ABI {field} exceeds u32: {source}")]
    FieldExceedsU32 {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("wgpu ABI {field} exceeds usize: {source}")]
    FieldExceedsUsize {
        field: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("truncated wgpu ABI {field}: needed {needed} bytes, {remaining} remaining")]
    TruncatedField {
        field: &'static str,
        needed: usize,
        remaining: usize,
    },
    #[error("nonzero wgpu ABI {field}")]
    NonZeroReservedField { field: &'static str },
    #[error("wgpu ABI {field} is not UTF-8: {source}")]
    InvalidUtf8 {
        field: &'static str,
        #[source]
        source: FromUtf8Error,
    },
    #[error("wgpu ABI collection count {count} ({minimum_entry_bytes}B min/entry) exceeds {remaining} remaining bytes")]
    CollectionCountExceedsRemainingBytes {
        count: usize,
        minimum_entry_bytes: usize,
        remaining: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuBackendAbi {
    pub shader: ShaderAbiCore,
    pub overrides: Vec<WgpuOverrideMap>,
    pub immediate_data_size: u32,
    pub immediate_stages: ShaderStages,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuOverrideMap {
    pub logical_id: u32,
    pub emitted_name: String,
}
