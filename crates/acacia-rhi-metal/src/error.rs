use std::{error::Error, fmt};

#[cfg(target_os = "macos")]
use acacia_rhi::RhiError;
use acacia_rhi::{ArtifactFormatId, BackendId, ShaderEntryPointId, ShaderStage};

use crate::{MetalAbiError, MetalTarget};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetalShaderError {
    WrongBackend {
        actual: BackendId,
    },
    UnsupportedFormat {
        actual: ArtifactFormatId,
    },
    InvalidAbi(MetalAbiError),
    ZeroDigest {
        kind: &'static str,
    },
    InterfaceDigestMismatch,
    UnsupportedTarget {
        target: MetalTarget,
    },
    MinimumOsVersionNotMet {
        required: [u16; 3],
    },
    EmptyLibraryPayload,
    LoadLibrary {
        driver_message: String,
    },
    MissingEntryPoint {
        stage: ShaderStage,
        id: ShaderEntryPointId,
    },
    MissingLibrarySymbol {
        symbol: String,
    },
    SpecializeFunction {
        symbol: String,
        driver_message: String,
    },
    WorkgroupExceedsPipelineLimit {
        entry_point: String,
        invocations: u32,
        max_threads_per_threadgroup: usize,
    },
    NativeSlotOutOfBounds {
        entry_point: String,
    },
    BindingResourceClassMismatch {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    BoundResourceClassMismatch {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    SizedBindingAbsent {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    SizedBindingNotStorageBuffer {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    StageBindingRequirementMismatch {
        group: u32,
        binding: u32,
        first_minimum_size: Option<u64>,
        second_minimum_size: Option<u64>,
    },
}

#[cfg(target_os = "macos")]
impl MetalShaderError {
    pub(crate) fn into_rhi(self) -> RhiError {
        RhiError::ShaderRejected(Box::new(self))
    }
}

impl fmt::Display for MetalShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongBackend { actual } => write!(f, "artifact targets backend {actual:?}, not Metal"),
            Self::UnsupportedFormat { actual } => write!(f, "unsupported Metal artifact format {actual:?}"),
            Self::InvalidAbi(error) => write!(f, "invalid Metal backend ABI: {error}"),
            Self::ZeroDigest { kind } => write!(f, "shader {kind} digest is zero"),
            Self::InterfaceDigestMismatch => f.write_str("Metal ABI was built for a different shader interface digest"),
            Self::UnsupportedTarget { target } => {
                write!(f, "Metal artifact target {target:?} does not target native macOS")
            }
            Self::MinimumOsVersionNotMet {
                required: [major, minor, patch],
            } => write!(f, "Metal artifact requires macOS {major}.{minor}.{patch} or newer"),
            Self::EmptyLibraryPayload => f.write_str("the precompiled Metal library is empty"),
            Self::LoadLibrary { driver_message } => write!(f, "Metal rejected shader library: {driver_message}"),
            Self::MissingEntryPoint { stage, id } => {
                write!(f, "Metal library has no {stage:?} entry point with ID {id:?}")
            }
            Self::MissingLibrarySymbol { symbol } => write!(f, "metallib symbol '{symbol}' is missing"),
            Self::SpecializeFunction { symbol, driver_message } => {
                write!(f, "Metal failed to specialize '{symbol}': {driver_message}")
            }
            Self::WorkgroupExceedsPipelineLimit {
                entry_point,
                invocations,
                max_threads_per_threadgroup,
            } => write!(
                f,
                "entry point '{entry_point}' workgroup ({invocations}) exceeds limit {max_threads_per_threadgroup}"
            ),
            Self::NativeSlotOutOfBounds { entry_point } => {
                write!(
                    f,
                    "entry point '{entry_point}' uses a native Metal slot outside backend limits"
                )
            }
            Self::BindingResourceClassMismatch {
                entry_point,
                group,
                binding,
            } => write!(
                f,
                "entry point '{entry_point}' native resource class disagrees with binding ({group}, {binding})"
            ),
            Self::BoundResourceClassMismatch {
                entry_point,
                group,
                binding,
            } => write!(
                f,
                "entry point '{entry_point}' Metal ABI disagrees with bound resource class at ({group}, {binding})"
            ),
            Self::SizedBindingAbsent {
                entry_point,
                group,
                binding,
            } => write!(
                f,
                "entry point '{entry_point}' sizes absent binding ({group}, {binding})"
            ),
            Self::SizedBindingNotStorageBuffer {
                entry_point,
                group,
                binding,
            } => write!(
                f,
                "entry point '{entry_point}' sizes non-storage-buffer binding ({group}, {binding})"
            ),
            Self::StageBindingRequirementMismatch { group, binding, .. } => {
                write!(f, "Metal shader stages disagree about binding {group}:{binding}")
            }
        }
    }
}

impl Error for MetalShaderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidAbi(error) => Some(error),
            _ => None,
        }
    }
}
