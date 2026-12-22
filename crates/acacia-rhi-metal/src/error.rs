#[cfg(target_os = "macos")]
use acacia_rhi::RhiError;
use acacia_rhi::{ArtifactFormatId, BackendId, ShaderEntryPointId, ShaderStage};

use crate::{MetalAbiError, MetalTarget};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MetalShaderError {
    #[error("artifact targets backend {actual:?}, not Metal")]
    WrongBackend { actual: BackendId },
    #[error("unsupported Metal artifact format {actual:?}")]
    UnsupportedFormat { actual: ArtifactFormatId },
    #[error("invalid Metal backend ABI: {0}")]
    InvalidAbi(#[source] MetalAbiError),
    #[error("shader {kind} digest is zero")]
    ZeroDigest { kind: &'static str },
    #[error("Metal ABI was built for a different shader interface digest")]
    InterfaceDigestMismatch,
    #[error("Metal artifact target {target:?} does not target native macOS")]
    UnsupportedTarget { target: MetalTarget },
    #[error("Metal artifact requires macOS {}.{}.{} or newer", .required[0], .required[1], .required[2])]
    MinimumOsVersionNotMet { required: [u16; 3] },
    #[error("the precompiled Metal library is empty")]
    EmptyLibraryPayload,
    #[error("Metal rejected shader library: {driver_message}")]
    LoadLibrary { driver_message: String },
    #[error("Metal library has no {stage:?} entry point with ID {id:?}")]
    MissingEntryPoint { stage: ShaderStage, id: ShaderEntryPointId },
    #[error("metallib symbol '{symbol}' is missing")]
    MissingLibrarySymbol { symbol: String },
    #[error("Metal failed to specialize '{symbol}': {driver_message}")]
    SpecializeFunction { symbol: String, driver_message: String },
    #[error("entry point '{entry_point}' workgroup ({invocations}) exceeds limit {max_threads_per_threadgroup}")]
    WorkgroupExceedsPipelineLimit {
        entry_point: String,
        invocations: u32,
        max_threads_per_threadgroup: usize,
    },
    #[error("entry point '{entry_point}' uses a native Metal slot outside backend limits")]
    NativeSlotOutOfBounds { entry_point: String },
    #[error("entry point '{entry_point}' native resource class disagrees with binding ({group}, {binding})")]
    BindingResourceClassMismatch {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    #[error("entry point '{entry_point}' Metal ABI disagrees with bound resource class at ({group}, {binding})")]
    BoundResourceClassMismatch {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    #[error("entry point '{entry_point}' sizes absent binding ({group}, {binding})")]
    SizedBindingAbsent {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    #[error("entry point '{entry_point}' sizes non-storage-buffer binding ({group}, {binding})")]
    SizedBindingNotStorageBuffer {
        entry_point: String,
        group: u32,
        binding: u32,
    },
    #[error("Metal shader stages disagree about binding {group}:{binding}")]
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
