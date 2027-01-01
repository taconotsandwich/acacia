use acacia_gpu::compute_buffer::ComputeDataError;
use acacia_gpu::compute_shader::{ComputeInputError, ComputeQueueError};
use acacia_gpu::{MAX_COMPUTE_BUFFER_BYTES, TextureFormat};
use acacia_script_host::ctx::AssetError;
use acacia_shader::ComputePackageError;

/// Why a compute shader call from a Rust script failed.
///
/// C# `ComputeShaderError` lists the same reasons in the same order.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ComputeShaderError {
    /// The world lacks the named resource. `GpuComputePlugin` installs the
    /// compute ones, and a new shader also needs `ShaderPlugin`'s cache.
    #[error("the world has no {0}, which compute shaders need")]
    MissingResource(&'static str),

    #[error("the shader asset is not loaded: {0}")]
    ShaderNotLoaded(#[from] AssetError),

    #[error("shader '{shader}' has no compute entry point")]
    NotComputeShader { shader: String },

    /// The shader library has no compiled package for the shader asset, or
    /// one that cannot be used.
    #[error("the compute package of the shader is unavailable: {reason}")]
    PackageUnavailable { reason: String },

    #[error("cannot create the compute shader module: {reason}")]
    ModuleNotCreated { reason: String },

    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("compute shader has no kernel '{name}'")]
    KernelNotFound { name: String },

    #[error("the kernel belongs to another compute shader")]
    ForeignKernel,

    #[error("no kernel of the compute shader uses an input '{name}'")]
    InputNotFound { name: String },

    #[error("the input belongs to another compute shader")]
    ForeignInput,

    #[error("compute shader input '{name}' is not {expected}")]
    InputTypeMismatch { name: String, expected: &'static str },

    #[error("compute shader values must be finite, which one for input '{name}' is not")]
    NonFiniteValue { name: String },

    #[error("compute shader input '{name}' cannot be set to a destroyed compute buffer")]
    InvalidBuffer { name: String },

    #[error("compute shader input '{name}' cannot be set to a nil texture")]
    NilTexture { name: String },

    #[error("storage texture input '{name}' declares {expected:?}, but the texture is {found:?}")]
    StorageFormatMismatch {
        name: String,
        expected: TextureFormat,
        found: TextureFormat,
    },

    #[error("storage texture input '{name}' takes a single-sample texture")]
    MultisampledStorageTexture { name: String },

    #[error("storage texture input '{name}' cannot be set to a destroyed render texture")]
    InvalidRenderTexture { name: String },

    #[error("dispatch workgroup counts must be positive")]
    EmptyGroupCount,

    #[error("compute shader input '{name}', which the kernel uses, is not set")]
    InputNotSet { name: String },

    #[error("invalid indirect arguments compute buffer handle")]
    InvalidIndirectBuffer,

    #[error("indirect arguments offset {offset} is not a multiple of 4")]
    MisalignedIndirectOffset { offset: u64 },

    #[error("indirect arguments at offset {offset} do not fit in a {size}-byte buffer")]
    IndirectArgumentsOutOfRange { offset: u64, size: u64 },
}

impl From<ComputePackageError> for ComputeShaderError {
    fn from(error: ComputePackageError) -> Self {
        match error {
            ComputePackageError::MissingComputeMetadata { shader } => Self::NotComputeShader { shader },
            other => Self::PackageUnavailable {
                reason: other.to_string(),
            },
        }
    }
}

impl From<ComputeInputError> for ComputeShaderError {
    fn from(error: ComputeInputError) -> Self {
        match error {
            ComputeInputError::InvalidShaderHandle => Self::InvalidShaderHandle,
            ComputeInputError::InputNotFound { name } => Self::InputNotFound { name },
            ComputeInputError::ForeignInput => Self::ForeignInput,
            ComputeInputError::InputTypeMismatch { name, expected } => Self::InputTypeMismatch { name, expected },
            ComputeInputError::NonFiniteValue { name } => Self::NonFiniteValue { name },
            ComputeInputError::InvalidBuffer { name } => Self::InvalidBuffer { name },
            ComputeInputError::NilTexture { name } => Self::NilTexture { name },
            ComputeInputError::StorageFormatMismatch { name, expected, found } => {
                Self::StorageFormatMismatch { name, expected, found }
            }
            ComputeInputError::MultisampledStorageTexture { name } => Self::MultisampledStorageTexture { name },
            ComputeInputError::InvalidRenderTexture { name } => Self::InvalidRenderTexture { name },
        }
    }
}

impl From<ComputeQueueError> for ComputeShaderError {
    fn from(error: ComputeQueueError) -> Self {
        match error {
            ComputeQueueError::InvalidShaderHandle => Self::InvalidShaderHandle,
            ComputeQueueError::KernelNotFound { name } => Self::KernelNotFound { name },
            ComputeQueueError::ForeignKernel => Self::ForeignKernel,
            ComputeQueueError::EmptyGroupCount => Self::EmptyGroupCount,
            ComputeQueueError::InputNotSet { name } => Self::InputNotSet { name },
            ComputeQueueError::InvalidIndirectBuffer => Self::InvalidIndirectBuffer,
            ComputeQueueError::MisalignedIndirectOffset { offset } => Self::MisalignedIndirectOffset { offset },
            ComputeQueueError::IndirectArgumentsOutOfRange { offset, size } => {
                Self::IndirectArgumentsOutOfRange { offset, size }
            }
        }
    }
}

/// Why a compute buffer call from a Rust script failed.
///
/// C# `ComputeBufferError` lists the same reasons in the same order.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ComputeBufferError {
    /// The world lacks the named resource, which `GpuComputePlugin` installs.
    #[error("the world has no {0}, which compute buffers need")]
    MissingResource(&'static str),

    #[error("a compute buffer needs a positive count and stride and at most {MAX_COMPUTE_BUFFER_BYTES} bytes")]
    InvalidSize,

    #[error("invalid compute buffer handle")]
    InvalidBufferHandle,

    #[error("the compute buffer holds {expected} bytes, and the data is {found}")]
    DataLengthMismatch { expected: usize, found: usize },
}

impl From<ComputeDataError> for ComputeBufferError {
    fn from(error: ComputeDataError) -> Self {
        match error {
            ComputeDataError::InvalidBufferHandle => Self::InvalidBufferHandle,
            ComputeDataError::DataLengthMismatch { expected, found } => Self::DataLengthMismatch { expected, found },
        }
    }
}
