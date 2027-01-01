use acacia_gpu::{
    ComputeBindingError, ComputeDispatchError, ComputeParameterError, MAX_COMPUTE_BUFFER_BYTES, TextureFormat,
};
use acacia_script_host::ctx::AssetError;

/// Why a compute shader call from a Rust script failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ComputeShaderError {
    /// The world lacks the named resource. `GpuComputePlugin` installs the
    /// compute ones, and a new shader also needs `ShaderPlugin`'s cache.
    #[error("the world has no {0}, which compute shaders need")]
    MissingResource(&'static str),

    #[error("cannot read the shader asset: {0}")]
    ShaderAsset(#[from] AssetError),

    #[error("the shader asset has no usable compute package: {0}")]
    ComputePackage(String),

    #[error("cannot create the compute shader module: {0}")]
    ShaderModule(String),

    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("compute shader has no parameter '{0}' of that size")]
    ParameterNotFound(String),

    #[error("compute shader parameter values must be finite")]
    NonFiniteValue,

    #[error("compute shader has no sampled texture binding '{0}'")]
    NotATextureBinding(String),

    #[error("compute shader has no storage texture binding '{0}'")]
    NotAStorageTextureBinding(String),

    #[error("storage texture binding '{name}' declares {expected:?}, but the texture is {found:?}")]
    StorageFormatMismatch {
        name: String,
        expected: TextureFormat,
        found: TextureFormat,
    },

    #[error("storage texture binding '{0}' takes a single-sample texture")]
    MultisampledStorageTexture(String),

    #[error("texture binding '{0}' cannot be nil")]
    NilTexture(String),

    #[error("cannot queue the dispatch: {0}")]
    Dispatch(String),
}

impl From<ComputeParameterError> for ComputeShaderError {
    fn from(error: ComputeParameterError) -> Self {
        match error {
            ComputeParameterError::InvalidShaderHandle => Self::InvalidShaderHandle,
            ComputeParameterError::ParameterNotFound { name } => Self::ParameterNotFound(name),
            ComputeParameterError::NonFiniteValue => Self::NonFiniteValue,
        }
    }
}

impl From<ComputeBindingError> for ComputeShaderError {
    fn from(error: ComputeBindingError) -> Self {
        match error {
            ComputeBindingError::InvalidShaderHandle => Self::InvalidShaderHandle,
            ComputeBindingError::NotATextureBinding { name } => Self::NotATextureBinding(name),
            ComputeBindingError::NotAStorageTextureBinding { name } => Self::NotAStorageTextureBinding(name),
            ComputeBindingError::NilTexture { name } => Self::NilTexture(name),
            ComputeBindingError::StorageFormatMismatch { name, expected, found } => {
                Self::StorageFormatMismatch { name, expected, found }
            }
            ComputeBindingError::MultisampledStorageTexture { name } => Self::MultisampledStorageTexture(name),
            ComputeBindingError::InvalidRuntimeRenderTextureHandle { name } => Self::Dispatch(format!(
                "invalid render texture handle for storage texture binding '{name}'"
            )),
        }
    }
}

impl From<ComputeDispatchError> for ComputeShaderError {
    fn from(error: ComputeDispatchError) -> Self {
        match error {
            ComputeDispatchError::InvalidShaderHandle => Self::InvalidShaderHandle,
            other => Self::Dispatch(other.to_string()),
        }
    }
}

/// Why a compute buffer call from a Rust script failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ComputeBufferError {
    /// The world lacks the named resource. `GpuComputePlugin` installs
    /// `ComputeBufferRegistry` and `BufferReadbackQueue`, and `GpuPlugin`
    /// installs `TextureReadbackQueue`.
    #[error("the world has no {0}, which compute buffers need")]
    MissingResource(&'static str),

    #[error("a compute buffer needs a positive count and stride and at most {MAX_COMPUTE_BUFFER_BYTES} bytes")]
    InvalidSize,

    #[error("the compute buffer is gone or the data is not count * stride bytes")]
    DataRejected,

    #[error("the compute buffer is gone or its GPU buffer cannot be made")]
    GpuBufferUnavailable,
}
