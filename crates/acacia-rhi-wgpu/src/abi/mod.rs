mod codec;

use std::{error::Error, fmt, num::TryFromIntError, string::FromUtf8Error};

use acacia_rhi::{ShaderAbiCore, ShaderAbiValidationError, ShaderStages};

pub use codec::decode_wgpu_backend_abi;
#[cfg(any(feature = "authoring", test))]
pub use codec::encode_wgpu_backend_abi;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WgpuAbiError {
    InvalidMagic {
        actual: [u8; 4],
        expected: [u8; 4],
    },
    UnsupportedVersion {
        actual: u32,
        expected: u32,
    },
    UnsupportedApiMajor {
        actual: u16,
        expected: u16,
    },
    ZeroEntryPointId {
        namespace: u64,
        local: u64,
    },
    UnknownShaderStage {
        value: u8,
    },
    UnknownImmediateStageBits {
        bits: u8,
    },
    TrailingBytes {
        remaining: usize,
    },
    InvalidShaderAbi(ShaderAbiValidationError),
    OverridesNotCanonicalOrder {
        previous: u32,
        current: u32,
    },
    DuplicateEmittedName {
        name: String,
    },
    InvalidWgslIdentifier {
        field: &'static str,
        name: String,
    },
    ImmediateDataMisaligned {
        size: u32,
        alignment: u32,
    },
    ImmediateDataPresenceMismatch {
        size: u32,
        stages: ShaderStages,
    },
    ImmediateDataStageNotPresent {
        immediate_stages: ShaderStages,
        present_stages: ShaderStages,
    },
    FieldExceedsU32 {
        field: &'static str,
        source: TryFromIntError,
    },
    FieldExceedsUsize {
        field: &'static str,
        source: TryFromIntError,
    },
    TruncatedField {
        field: &'static str,
        needed: usize,
        remaining: usize,
    },
    NonZeroReservedField {
        field: &'static str,
    },
    InvalidUtf8 {
        field: &'static str,
        source: FromUtf8Error,
    },
    CollectionCountExceedsRemainingBytes {
        count: usize,
        minimum_entry_bytes: usize,
        remaining: usize,
    },
}

impl fmt::Display for WgpuAbiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMagic { actual, expected } => {
                write!(f, "wgpu ABI magic {actual:?} does not match expected {expected:?}")
            }
            Self::UnsupportedVersion { actual, expected } => {
                write!(f, "wgpu shader ABI: unsupported version {actual}; expected {expected}")
            }
            Self::UnsupportedApiMajor { actual, expected } => {
                write!(f, "wgpu ABI targets API {actual}, expected {expected}")
            }
            Self::ZeroEntryPointId { namespace, local } => {
                write!(f, "wgpu ABI entry point ID ({namespace}, {local}) is zero")
            }
            Self::UnknownShaderStage { value } => write!(f, "unknown wgpu shader stage {value}"),
            Self::UnknownImmediateStageBits { bits } => {
                write!(f, "wgpu ABI has unknown immediate stage bits {bits:#x}")
            }
            Self::TrailingBytes { remaining } => {
                write!(f, "{remaining} trailing bytes after wgpu ABI")
            }
            Self::InvalidShaderAbi(error) => write!(f, "{error}"),
            Self::OverridesNotCanonicalOrder { previous, current } => write!(
                f,
                "wgpu ABI overrides are not in canonical logical ID order ({previous} precedes {current})"
            ),
            Self::DuplicateEmittedName { name } => {
                write!(f, "wgpu ABI contains duplicate emitted name '{name}'")
            }
            Self::InvalidWgslIdentifier { field, name } => {
                write!(f, "wgpu ABI {field} '{name}' is not a valid WGSL identifier")
            }
            Self::ImmediateDataMisaligned { size, alignment } => {
                write!(f, "wgpu ABI immediate-data size {size} is not aligned to {alignment}")
            }
            Self::ImmediateDataPresenceMismatch { size, stages } => write!(
                f,
                "wgpu ABI immediate-data size {size} conflicts with stage mask {stages:?}"
            ),
            Self::ImmediateDataStageNotPresent {
                immediate_stages,
                present_stages,
            } => write!(
                f,
                "wgpu ABI immediate-data stages {immediate_stages:?} \
                 are not a subset of entry stages {present_stages:?}"
            ),
            Self::FieldExceedsU32 { field, source } => {
                write!(f, "wgpu ABI {field} exceeds u32: {source}")
            }
            Self::FieldExceedsUsize { field, source } => {
                write!(f, "wgpu ABI {field} exceeds usize: {source}")
            }
            Self::TruncatedField {
                field,
                needed,
                remaining,
            } => write!(
                f,
                "truncated wgpu ABI {field}: needed {needed} bytes, {remaining} remaining"
            ),
            Self::NonZeroReservedField { field } => write!(f, "nonzero wgpu ABI {field}"),
            Self::InvalidUtf8 { field, source } => {
                write!(f, "wgpu ABI {field} is not UTF-8: {source}")
            }
            Self::CollectionCountExceedsRemainingBytes {
                count,
                minimum_entry_bytes,
                remaining,
            } => write!(
                f,
                "wgpu ABI collection count {count} ({minimum_entry_bytes}B min/entry) \
                 exceeds {remaining} remaining bytes"
            ),
        }
    }
}

impl Error for WgpuAbiError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidShaderAbi(error) => Some(error),
            Self::FieldExceedsU32 { source, .. } | Self::FieldExceedsUsize { source, .. } => Some(source),
            Self::InvalidUtf8 { source, .. } => Some(source),
            _ => None,
        }
    }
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
