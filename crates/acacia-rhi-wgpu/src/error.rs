use std::{error::Error, fmt, str::Utf8Error};

use acacia_rhi::{ArtifactFormatId, BackendId, RhiError, ShaderStage, ShaderStages};

use crate::WgpuAbiError;

#[derive(Debug)]
pub enum WgpuShaderError {
    WrongBackend {
        actual: BackendId,
    },
    UnsupportedFormat {
        actual: ArtifactFormatId,
    },
    InvalidUtf8(Utf8Error),
    ZeroDigest {
        kind: &'static str,
    },
    InvalidAbi(WgpuAbiError),
    InterfaceDigestMismatch,
    WgslParse(Box<naga::front::wgsl::ParseError>),
    WgslValidation(Box<naga::WithSpan<naga::valid::ValidationError>>),
    TypeLayout(naga::proc::LayoutError),
    EntryPointCountMismatch {
        abi: usize,
        module: usize,
    },
    MissingEntryPoint {
        symbol: String,
    },
    EntryPointStageMismatch {
        symbol: String,
        expected: ShaderStage,
        actual: ShaderStage,
    },
    OverrideCountMismatch {
        abi: usize,
        module: usize,
    },
    UnnamedOverride,
    UnsupportedOverrideType {
        name: String,
    },
    DuplicateOverrideName {
        name: String,
    },
    MissingOverride {
        name: String,
    },
    MultipleImmediateDataDeclarations,
    ImmediateDataMismatch {
        abi_size: u32,
        abi_stages: ShaderStages,
        module_size: u32,
        module_stages: ShaderStages,
    },
    ImmediateDataSizeOverflow {
        size: u32,
    },
    UnsupportedShaderStage,
    OverrideSizedBindingArray {
        group: u32,
        binding: u32,
    },
    UnsupportedBindingAddressSpace {
        group: u32,
        binding: u32,
    },
    UnsupportedSampledTextureScalarKind,
    UnsupportedStorageTextureFormat,
    UnsupportedExternalTexture,
    UnsupportedTextureViewDimension,
    UnsupportedStorageTextureAccess,
    WorkgroupMemorySizeOverflow {
        current: u32,
        additional: u32,
    },
}

impl WgpuShaderError {
    pub(crate) fn into_rhi(self) -> RhiError {
        RhiError::ShaderRejected(Box::new(self))
    }
}

impl fmt::Display for WgpuShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongBackend { actual } => write!(f, "artifact targets backend {actual:?}, not wgpu"),
            Self::UnsupportedFormat { actual } => write!(f, "unsupported wgpu artifact format {actual:?}"),
            Self::InvalidUtf8(error) => write!(f, "WGSL payload is not UTF-8: {error}"),
            Self::ZeroDigest { kind } => write!(f, "shader {kind} digest is zero"),
            Self::InvalidAbi(error) => write!(f, "{error}"),
            Self::InterfaceDigestMismatch => {
                f.write_str("wgpu ABI interface digest does not match the shader descriptor")
            }
            Self::WgslParse(error) => write!(f, "WGSL parsing failed: {error}"),
            Self::WgslValidation(error) => write!(f, "WGSL validation failed: {error}"),
            Self::TypeLayout(error) => write!(f, "WGSL type layout failed: {error}"),
            Self::EntryPointCountMismatch { abi, module } => {
                write!(f, "wgpu ABI declares {abi} entry points, but WGSL contains {module}")
            }
            Self::MissingEntryPoint { symbol } => write!(f, "wgpu ABI entry point '{symbol}' is absent from WGSL"),
            Self::EntryPointStageMismatch {
                symbol,
                expected,
                actual,
            } => write!(
                f,
                "wgpu ABI stage {expected:?} for entry point '{symbol}' does not match WGSL stage {actual:?}"
            ),
            Self::OverrideCountMismatch { abi, module } => {
                write!(f, "wgpu ABI declares {abi} overrides, but WGSL contains {module}")
            }
            Self::UnnamedOverride => f.write_str("WGSL contains an unnamed override"),
            Self::UnsupportedOverrideType { name } => write!(f, "WGSL override '{name}' has an unsupported type"),
            Self::DuplicateOverrideName { name } => write!(f, "WGSL contains duplicate override name '{name}'"),
            Self::MissingOverride { name } => write!(f, "wgpu ABI override '{name}' is absent from WGSL"),
            Self::MultipleImmediateDataDeclarations => {
                f.write_str("WGSL contains more than one immediate-data declaration")
            }
            Self::ImmediateDataMismatch {
                abi_size,
                abi_stages,
                module_size,
                module_stages,
            } => write!(
                f,
                "wgpu ABI immediate data ({abi_size}B, {abi_stages:?}) \
                 differs from WGSL ({module_size}B, {module_stages:?})"
            ),
            Self::ImmediateDataSizeOverflow { size } => write!(f, "WGSL immediate-data size {size} overflows u32"),
            Self::UnsupportedShaderStage => f.write_str("WGSL contains a stage unsupported by acacia-rhi"),
            Self::OverrideSizedBindingArray { group, binding } => write!(
                f,
                "WGSL resource binding array {group}:{binding} size cannot depend on pipeline overrides"
            ),
            Self::UnsupportedBindingAddressSpace { group, binding } => {
                write!(f, "WGSL binding {group}:{binding} has an unsupported address space")
            }
            Self::UnsupportedSampledTextureScalarKind => f.write_str("WGSL sampled texture scalar kind is unsupported"),
            Self::UnsupportedStorageTextureFormat => {
                f.write_str("WGSL storage texture format is unsupported by the RHI")
            }
            Self::UnsupportedExternalTexture => f.write_str("WGSL external textures are unsupported by the RHI"),
            Self::UnsupportedTextureViewDimension => f.write_str("WGSL texture view dimension is invalid"),
            Self::UnsupportedStorageTextureAccess => f.write_str("WGSL storage texture access is unsupported"),
            Self::WorkgroupMemorySizeOverflow { current, additional } => {
                write!(f, "workgroup memory size ({current} + {additional}) overflows u32")
            }
        }
    }
}

impl Error for WgpuShaderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidUtf8(error) => Some(error),
            Self::InvalidAbi(error) => Some(error),
            Self::WgslParse(error) => Some(error.as_ref()),
            Self::WgslValidation(error) => Some(error.as_ref()),
            Self::TypeLayout(error) => Some(error),
            _ => None,
        }
    }
}
