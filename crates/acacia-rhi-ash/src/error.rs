use std::{error::Error, ffi::NulError, fmt, io};

use acacia_rhi::{ArtifactFormatId, BackendId, GraphicsFeatures, RhiError, ShaderStage};
use ash::vk;

use crate::AshAbiError;

#[derive(Debug)]
pub enum AshShaderError {
    DriverRejected {
        operation: &'static str,
        result: vk::Result,
    },
    WrongBackend {
        actual: BackendId,
    },
    UnsupportedFormat {
        actual: ArtifactFormatId,
    },
    ZeroDigest {
        kind: &'static str,
    },
    InvalidAbi(AshAbiError),
    InterfaceDigestMismatch,
    TargetApiVersionOutOfRange {
        api_version: [u16; 3],
    },
    UnsupportedTargetApiVersion {
        target: [u16; 3],
        device_api_version: u32,
    },
    UnsupportedTargetSpirvVersion {
        spirv_version: [u16; 2],
        api_version: [u16; 3],
        max_spirv_version: [u16; 2],
    },
    MalformedSpirvPayloadLength {
        byte_len: usize,
    },
    InvalidSpirvMagic {
        magic: u32,
    },
    SpirvPayloadVersionMismatch {
        payload_version: [u16; 2],
        abi_version: [u16; 2],
    },
    ReadSpirv(io::Error),
    TruncatedSpirvInstructionStream,
    MalformedSpirvCapabilityInstruction {
        word_count: usize,
    },
    UnknownSpirvCapability {
        raw: u32,
    },
    DisabledSpirvCapability {
        capability: spirv::Capability,
    },
    ReflectionPayloadDigestMismatch,
    MissingRequiredDeviceFeatures {
        missing_features: GraphicsFeatures,
        missing_sample_rate_shading: bool,
    },
    NonIdentityDescriptorBindingMap {
        symbol: String,
        group: u32,
        binding: u32,
        descriptor_set: u32,
        descriptor_binding: u32,
    },
    EntryPointContainsNul {
        symbol: String,
        source: NulError,
    },
    #[cfg(any(feature = "authoring", test))]
    SpirvValidation(Box<naga::WithSpan<naga::valid::ValidationError>>),
    #[cfg(any(feature = "authoring", test))]
    SpirvTypeLayout(naga::proc::LayoutError),
    UnsupportedComponentDecoration,
    BuiltInIoComponentCountOverflow,
    NonScalarOrVectorLocationIo {
        location: u32,
    },
    UnboundStageIoLeaf,
    UnresolvedBuiltInIoArraySize,
    UnsupportedBuiltInIoType,
    DuplicateStageIoLocation {
        location: u32,
        blend_src: Option<u32>,
    },
    UnsupportedLocationScalarKind,
    EntryPointCountMismatch {
        abi: usize,
        module: usize,
    },
    MissingEntryPoint {
        symbol: String,
        stage: ShaderStage,
    },
    WorkgroupMemorySizeOverflow {
        current: u32,
        additional: u32,
    },
    EntryPointMetadataMismatch {
        symbol: String,
    },
    UnmappedShaderBinding {
        group: u32,
        binding: u32,
    },
    UnresolvedBindingArraySize {
        group: u32,
        binding: u32,
    },
    UnsupportedBindingAddressSpace {
        group: u32,
        binding: u32,
    },
    UnsupportedTextureViewDimension,
    UnsupportedSampledTextureScalarKind,
    UnsupportedStorageTextureFormat,
    UnsupportedExternalTexture,
    UnsupportedStorageTextureAccess,
    ImmediateDataSizeOverflow {
        size: u32,
    },
}

impl AshShaderError {
    pub(crate) fn into_rhi(self) -> RhiError {
        RhiError::ShaderRejected(Box::new(self))
    }
}

impl fmt::Display for AshShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DriverRejected { operation, result } => write!(f, "{operation}: {result}"),
            Self::WrongBackend { actual } => write!(f, "artifact targets backend {actual:?}, not Vulkan"),
            Self::UnsupportedFormat { actual } => write!(f, "unsupported Vulkan artifact format {actual:?}"),
            Self::ZeroDigest { kind } => write!(f, "shader {kind} digest is zero"),
            Self::InvalidAbi(error) => write!(f, "invalid Vulkan backend ABI: {error}"),
            Self::InterfaceDigestMismatch => {
                f.write_str("Vulkan ABI was built for a different shader interface digest")
            }
            Self::TargetApiVersionOutOfRange { api_version } => {
                write!(f, "Vulkan ABI target version {api_version:?} is out of range")
            }
            Self::UnsupportedTargetApiVersion {
                target: [major, minor, patch],
                ..
            } => write!(
                f,
                "Vulkan ABI targets {major}.{minor}.{patch}, outside the device API range"
            ),
            Self::UnsupportedTargetSpirvVersion {
                spirv_version: [spv_major, spv_minor],
                api_version: [major, minor, _],
                ..
            } => write!(
                f,
                "SPIR-V {spv_major}.{spv_minor} is unsupported by Vulkan {major}.{minor}"
            ),
            Self::MalformedSpirvPayloadLength { byte_len } => {
                write!(
                    f,
                    "SPIR-V payload ({byte_len} bytes) is not a complete word-aligned module"
                )
            }
            Self::InvalidSpirvMagic { magic } => {
                write!(f, "SPIR-V payload magic {magic:#010x} is not a little-endian module")
            }
            Self::SpirvPayloadVersionMismatch {
                payload_version: [p_major, p_minor],
                abi_version: [a_major, a_minor],
            } => write!(
                f,
                "SPIR-V payload version {p_major}.{p_minor} differs from ABI target {a_major}.{a_minor}"
            ),
            Self::ReadSpirv(error) => write!(f, "invalid SPIR-V payload: {error}"),
            Self::TruncatedSpirvInstructionStream => f.write_str("SPIR-V instruction stream is truncated"),
            Self::MalformedSpirvCapabilityInstruction { word_count } => {
                write!(f, "SPIR-V capability instruction has invalid word count {word_count}")
            }
            Self::UnknownSpirvCapability { raw } => write!(f, "SPIR-V declares unknown capability {raw}"),
            Self::DisabledSpirvCapability { capability } => {
                write!(f, "SPIR-V capability {capability:?} is not enabled on this device")
            }
            Self::ReflectionPayloadDigestMismatch => {
                f.write_str("SPIR-V payload differs from its baked reflection digest")
            }
            Self::MissingRequiredDeviceFeatures { .. } => {
                f.write_str("SPIR-V baked reflection requires features not enabled on this device")
            }
            Self::NonIdentityDescriptorBindingMap {
                symbol,
                group,
                binding,
                descriptor_set,
                descriptor_binding,
            } => write!(
                f,
                "Vulkan entry point '{symbol}' maps ({group}, {binding}) to ({descriptor_set}, {descriptor_binding})"
            ),
            Self::EntryPointContainsNul { symbol, .. } => {
                write!(f, "Vulkan entry point '{symbol}' contains a NUL byte")
            }
            #[cfg(any(feature = "authoring", test))]
            Self::SpirvValidation(error) => write!(f, "SPIR-V validation failed: {error}"),
            #[cfg(any(feature = "authoring", test))]
            Self::SpirvTypeLayout(error) => write!(f, "SPIR-V type layout failed: {error}"),
            Self::UnsupportedComponentDecoration => {
                f.write_str("SPIR-V Component decorations are unsupported by Vulkan reflection")
            }
            Self::BuiltInIoComponentCountOverflow => f.write_str("SPIR-V built-in I/O component count overflows u32"),
            Self::NonScalarOrVectorLocationIo { location } => {
                write!(f, "SPIR-V location {location} I/O is not a scalar or vector")
            }
            Self::UnboundStageIoLeaf => f.write_str("SPIR-V stage I/O leaf has no binding"),
            Self::UnresolvedBuiltInIoArraySize => f.write_str("SPIR-V built-in I/O array size is unresolved"),
            Self::UnsupportedBuiltInIoType => f.write_str("SPIR-V built-in I/O type is unsupported"),
            Self::DuplicateStageIoLocation { location, blend_src } => {
                write!(
                    f,
                    "SPIR-V stage I/O location {location} (blend_src {blend_src:?}) is duplicated"
                )
            }
            Self::UnsupportedLocationScalarKind => f.write_str("SPIR-V location scalar kind is unsupported"),
            Self::EntryPointCountMismatch { abi, module } => {
                write!(
                    f,
                    "SPIR-V declares {module} entry points, but Vulkan ABI declares {abi}"
                )
            }
            Self::MissingEntryPoint { symbol, stage } => {
                write!(f, "SPIR-V {stage:?} entry point '{symbol}' differs from its Vulkan ABI")
            }
            Self::WorkgroupMemorySizeOverflow { current, additional } => {
                write!(
                    f,
                    "SPIR-V workgroup memory size ({current} + {additional}) overflows u32"
                )
            }
            Self::EntryPointMetadataMismatch { symbol } => {
                write!(f, "SPIR-V entry point '{symbol}' metadata differs from its Vulkan ABI")
            }
            Self::UnmappedShaderBinding { group, binding } => {
                write!(f, "Vulkan ABI references unmapped shader binding ({group}, {binding})")
            }
            Self::UnresolvedBindingArraySize { group, binding } => write!(
                f,
                "SPIR-V resource binding array ({group}, {binding}) size depends on an unresolved constant"
            ),
            Self::UnsupportedBindingAddressSpace { group, binding } => {
                write!(f, "SPIR-V binding {group}:{binding} has an unsupported address space")
            }
            Self::UnsupportedTextureViewDimension => f.write_str("SPIR-V texture view dimension is invalid"),
            Self::UnsupportedSampledTextureScalarKind => {
                f.write_str("SPIR-V sampled texture scalar kind is unsupported")
            }
            Self::UnsupportedStorageTextureFormat => {
                f.write_str("SPIR-V storage texture format is unsupported by the RHI")
            }
            Self::UnsupportedExternalTexture => f.write_str("SPIR-V external textures are unsupported by the RHI"),
            Self::UnsupportedStorageTextureAccess => f.write_str("SPIR-V storage texture access is unsupported"),
            Self::ImmediateDataSizeOverflow { size } => {
                write!(f, "SPIR-V immediate data size {size} overflows u32")
            }
        }
    }
}

impl Error for AshShaderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::DriverRejected { result, .. } => Some(result),
            Self::InvalidAbi(error) => Some(error),
            Self::ReadSpirv(error) => Some(error),
            Self::EntryPointContainsNul { source, .. } => Some(source),
            #[cfg(any(feature = "authoring", test))]
            Self::SpirvValidation(error) => Some(error.as_ref()),
            #[cfg(any(feature = "authoring", test))]
            Self::SpirvTypeLayout(error) => Some(error),
            _ => None,
        }
    }
}
