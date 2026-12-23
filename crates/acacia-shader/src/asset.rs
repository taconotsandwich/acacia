pub(crate) mod codec;

use acacia_core::{Asset, Resource};
#[cfg(feature = "compute")]
use acacia_gpu::{ComputeShaderMetadata, ComputeShaderPackageError};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

#[cfg(feature = "compute")]
use crate::ShaderError;
use crate::VariantKey;

/// Error returned when resolving a compute shader package from a [`Shader`] asset.
#[cfg(feature = "compute")]
#[derive(Debug, thiserror::Error)]
pub enum ComputePackageError {
    #[error("shader '{shader}' has no compute entry point")]
    MissingComputeMetadata { shader: String },
    #[error(transparent)]
    Library(#[from] ShaderError),
    #[error(transparent)]
    Package(#[from] ComputeShaderPackageError),
}

/// A baked shader asset: the variant key of its compiled package in the
/// shader library and, for a compute shader, its reflected metadata. The
/// [`crate::engine`] functions build and read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shader {
    pub(crate) key: VariantKey,
    #[cfg(feature = "compute")]
    pub(crate) compute: Option<ComputeShaderMetadata>,
}

impl Resource for Shader {}
impl Asset for Shader {
    const TYPE_NAME: &'static str = "acacia.shader.shader";
}

pub struct ShaderLoader;

impl AssetLoader for ShaderLoader {
    type Asset = Shader;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<Shader, AssetError> {
        crate::engine::decode_shader(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["wgsl"]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid baked shader asset: {reason}")]
pub struct ShaderCodecError {
    reason: String,
}

impl ShaderCodecError {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self { reason: reason.into() }
    }
}

#[cfg(test)]
#[path = "tests/asset/mod.rs"]
mod tests;
