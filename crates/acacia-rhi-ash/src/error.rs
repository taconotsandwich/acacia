use std::{ffi::NulError, io};

use acacia_rhi::{ArtifactFormatId, BackendId, GraphicsFeatures, RhiError, ShaderStage};
use ash::vk;

use crate::AshAbiError;

#[derive(Debug, thiserror::Error)]
pub enum AshShaderError {
    #[error("{operation}: {result}")]
    DriverRejected {
        operation: &'static str,
        #[source]
        result: vk::Result,
    },
    #[error("artifact targets backend {actual:?}, not Vulkan")]
    WrongBackend { actual: BackendId },
    #[error("unsupported Vulkan artifact format {actual:?}")]
    UnsupportedFormat { actual: ArtifactFormatId },
    #[error("shader {kind} digest is zero")]
    ZeroDigest { kind: &'static str },
    #[error("invalid Vulkan backend ABI: {0}")]
    InvalidAbi(#[source] AshAbiError),
    #[error("Vulkan ABI was built for a different shader interface digest")]
    InterfaceDigestMismatch,
    #[error("Vulkan ABI target version {api_version:?} is out of range")]
    TargetApiVersionOutOfRange { api_version: [u16; 3] },
    #[error("Vulkan ABI targets {}.{}.{}, outside the device API range", .target[0], .target[1], .target[2])]
    UnsupportedTargetApiVersion { target: [u16; 3], device_api_version: u32 },
    #[error(
        "SPIR-V {}.{} is unsupported by Vulkan {}.{}",
        .spirv_version[0], .spirv_version[1], .api_version[0], .api_version[1]
    )]
    UnsupportedTargetSpirvVersion {
        spirv_version: [u16; 2],
        api_version: [u16; 3],
        max_spirv_version: [u16; 2],
    },
    #[error("SPIR-V payload ({byte_len} bytes) is not a complete word-aligned module")]
    MalformedSpirvPayloadLength { byte_len: usize },
    #[error("SPIR-V payload magic {magic:#010x} is not a little-endian module")]
    InvalidSpirvMagic { magic: u32 },
    #[error(
        "SPIR-V payload version {}.{} differs from ABI target {}.{}",
        .payload_version[0], .payload_version[1], .abi_version[0], .abi_version[1]
    )]
    SpirvPayloadVersionMismatch {
        payload_version: [u16; 2],
        abi_version: [u16; 2],
    },
    #[error("invalid SPIR-V payload: {0}")]
    ReadSpirv(#[source] io::Error),
    #[error("SPIR-V instruction stream is truncated")]
    TruncatedSpirvInstructionStream,
    #[error("SPIR-V capability instruction has invalid word count {word_count}")]
    MalformedSpirvCapabilityInstruction { word_count: usize },
    #[error("SPIR-V declares unknown capability {raw}")]
    UnknownSpirvCapability { raw: u32 },
    #[error("SPIR-V capability {capability:?} is not enabled on this device")]
    DisabledSpirvCapability { capability: spirv::Capability },
    #[error("SPIR-V payload differs from its baked reflection digest")]
    ReflectionPayloadDigestMismatch,
    #[error("SPIR-V baked reflection requires features not enabled on this device")]
    MissingRequiredDeviceFeatures {
        missing_features: GraphicsFeatures,
        missing_sample_rate_shading: bool,
    },
    #[error("Vulkan entry point '{symbol}' maps ({group}, {binding}) to ({descriptor_set}, {descriptor_binding})")]
    NonIdentityDescriptorBindingMap {
        symbol: String,
        group: u32,
        binding: u32,
        descriptor_set: u32,
        descriptor_binding: u32,
    },
    #[error("Vulkan entry point '{symbol}' contains a NUL byte")]
    EntryPointContainsNul {
        symbol: String,
        #[source]
        source: NulError,
    },
    #[cfg(any(feature = "authoring", test))]
    #[error("SPIR-V validation failed: {0}")]
    SpirvValidation(#[source] Box<naga::WithSpan<naga::valid::ValidationError>>),
    #[cfg(any(feature = "authoring", test))]
    #[error("SPIR-V type layout failed: {0}")]
    SpirvTypeLayout(#[source] naga::proc::LayoutError),
    #[error("SPIR-V Component decorations are unsupported by Vulkan reflection")]
    UnsupportedComponentDecoration,
    #[error("SPIR-V built-in I/O component count overflows u32")]
    BuiltInIOComponentCountOverflow,
    #[error("SPIR-V location {location} I/O is not a scalar or vector")]
    NonScalarOrVectorLocationIO { location: u32 },
    #[error("SPIR-V stage I/O leaf has no binding")]
    UnboundStageIOLeaf,
    #[error("SPIR-V built-in I/O array size is unresolved")]
    UnresolvedBuiltInIOArraySize,
    #[error("SPIR-V built-in I/O type is unsupported")]
    UnsupportedBuiltInIOType,
    #[error("SPIR-V stage I/O location {location} (blend_src {blend_src:?}) is duplicated")]
    DuplicateStageIOLocation { location: u32, blend_src: Option<u32> },
    #[error("SPIR-V location scalar kind is unsupported")]
    UnsupportedLocationScalarKind,
    #[error("SPIR-V declares {module} entry points, but Vulkan ABI declares {abi}")]
    EntryPointCountMismatch { abi: usize, module: usize },
    #[error("SPIR-V {stage:?} entry point '{symbol}' differs from its Vulkan ABI")]
    MissingEntryPoint { symbol: String, stage: ShaderStage },
    #[error("SPIR-V workgroup memory size ({current} + {additional}) overflows u32")]
    WorkgroupMemorySizeOverflow { current: u32, additional: u32 },
    #[error("SPIR-V entry point '{symbol}' metadata differs from its Vulkan ABI")]
    EntryPointMetadataMismatch { symbol: String },
    #[error("Vulkan ABI references unmapped shader binding ({group}, {binding})")]
    UnmappedShaderBinding { group: u32, binding: u32 },
    #[error("SPIR-V resource binding array ({group}, {binding}) size depends on an unresolved constant")]
    UnresolvedBindingArraySize { group: u32, binding: u32 },
    #[error("SPIR-V binding {group}:{binding} has an unsupported address space")]
    UnsupportedBindingAddressSpace { group: u32, binding: u32 },
    #[error("SPIR-V texture view dimension is invalid")]
    UnsupportedTextureViewDimension,
    #[error("SPIR-V sampled texture scalar kind is unsupported")]
    UnsupportedSampledTextureScalarKind,
    #[error("SPIR-V storage texture format is unsupported by the RHI")]
    UnsupportedStorageTextureFormat,
    #[error("SPIR-V external textures are unsupported by the RHI")]
    UnsupportedExternalTexture,
    #[error("SPIR-V storage texture access is unsupported")]
    UnsupportedStorageTextureAccess,
    #[error("SPIR-V immediate data size {size} overflows u32")]
    ImmediateDataSizeOverflow { size: u32 },
}

impl AshShaderError {
    pub(crate) fn into_rhi(self) -> RhiError {
        RhiError::ShaderRejected(Box::new(self))
    }
}
