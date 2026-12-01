mod codec;

use acacia_core::{Asset, Resource};
#[cfg(feature = "compute")]
use acacia_gpu::{ComputeShaderMetadata, ComputeShaderPackage};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

#[cfg(feature = "compute")]
use crate::ShaderLibrary;
use crate::VariantKey;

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
    pub fn compute_package(&self, library: &ShaderLibrary) -> Result<ComputeShaderPackage, String> {
        let metadata = self
            .compute
            .as_ref()
            .ok_or_else(|| format!("shader '{}' has no compute entry point", self.key.shader))?
            .clone();
        let shader = library.package(&self.key).map_err(|error| error.to_string())?.clone();
        ComputeShaderPackage::new(shader, metadata).map_err(|error| error.to_string())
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
