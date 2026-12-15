mod codec;

use acacia_core::{Asset, Resource};
#[cfg(feature = "compute")]
use acacia_gpu::{ComputeShaderMetadata, ComputeShaderPackage, ComputeShaderPackageError};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::VariantKey;
#[cfg(feature = "compute")]
use crate::{ShaderError, ShaderLibrary};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shader {
    key: VariantKey,
    #[cfg(feature = "compute")]
    compute: Option<ComputeShaderMetadata>,
}

impl Shader {
    pub fn new(key: VariantKey) -> Self {
        Self {
            key,
            #[cfg(feature = "compute")]
            compute: None,
        }
    }

    #[cfg(feature = "compute")]
    pub fn with_compute(key: VariantKey, compute: ComputeShaderMetadata) -> Self {
        Self {
            key,
            compute: Some(compute),
        }
    }

    pub fn key(&self) -> &VariantKey {
        &self.key
    }

    #[cfg(feature = "compute")]
    pub fn compute(&self) -> Option<&ComputeShaderMetadata> {
        self.compute.as_ref()
    }

    #[cfg(feature = "compute")]
    pub fn compute_package(&self, library: &ShaderLibrary) -> Result<ComputeShaderPackage, ComputePackageError> {
        let metadata = self
            .compute
            .as_ref()
            .ok_or_else(|| ComputePackageError::MissingComputeMetadata {
                shader: self.key.shader.clone(),
            })?
            .clone();
        let shader = library.package(&self.key)?.clone();
        Ok(ComputeShaderPackage::new(shader, metadata)?)
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn encode(&self) -> Result<Vec<u8>, ShaderCodecError> {
        codec::encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ShaderCodecError> {
        codec::decode(bytes)
    }
}

impl Resource for Shader {}
impl Asset for Shader {
    const TYPE_NAME: &'static str = "acacia.shader.shader";
}

pub struct ShaderLoader;

impl AssetLoader for ShaderLoader {
    type Asset = Shader;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<Shader, AssetError> {
        Shader::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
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
