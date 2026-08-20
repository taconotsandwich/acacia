mod codec;

#[cfg(feature = "compute")]
use std::collections::HashSet;

use acacia_core::{Asset, Resource};
#[cfg(feature = "compute")]
use acacia_gpu::{
    ComputeKernelDescriptor, ComputeShaderPackage, ComputeStorageBufferLayout,
    ComputeTextureLayout, ComputeUniformField, ComputeUniformLayout,
};
use acacia_loader::{AssetError, AssetLoader, LoadContext};

#[cfg(feature = "compute")]
use crate::ShaderLibrary;
use crate::VariantKey;

#[cfg(feature = "compute")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeShaderMetadata {
    kernels: Vec<ComputeKernelDescriptor>,
    uniforms: Vec<ComputeUniformField>,
    storage_buffers: Vec<ComputeStorageBufferLayout>,
    uniform_buffers: Vec<ComputeUniformLayout>,
    textures: Vec<ComputeTextureLayout>,
    uniform_size: usize,
}

#[cfg(feature = "compute")]
impl ComputeShaderMetadata {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kernels: Vec<ComputeKernelDescriptor>,
        uniforms: Vec<ComputeUniformField>,
        storage_buffers: Vec<ComputeStorageBufferLayout>,
        uniform_buffers: Vec<ComputeUniformLayout>,
        textures: Vec<ComputeTextureLayout>,
        uniform_size: usize,
    ) -> Result<Self, ShaderCodecError> {
        validate_metadata(
            &kernels,
            &uniforms,
            &storage_buffers,
            &uniform_buffers,
            &textures,
            uniform_size,
        )?;
        Ok(Self {
            kernels,
            uniforms,
            storage_buffers,
            uniform_buffers,
            textures,
            uniform_size,
        })
    }

    pub fn kernels(&self) -> &[ComputeKernelDescriptor] {
        &self.kernels
    }

    pub fn uniforms(&self) -> &[ComputeUniformField] {
        &self.uniforms
    }

    pub fn storage_buffers(&self) -> &[ComputeStorageBufferLayout] {
        &self.storage_buffers
    }

    pub fn uniform_buffers(&self) -> &[ComputeUniformLayout] {
        &self.uniform_buffers
    }

    pub fn textures(&self) -> &[ComputeTextureLayout] {
        &self.textures
    }

    pub fn uniform_size(&self) -> usize {
        self.uniform_size
    }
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
    pub fn compute_package(&self, library: &ShaderLibrary) -> Result<ComputeShaderPackage, String> {
        let metadata = self
            .compute
            .as_ref()
            .ok_or_else(|| format!("shader '{}' has no compute entry point", self.key.shader))?;
        let shader = library
            .package(&self.key)
            .map_err(|error| error.to_string())?
            .clone();
        ComputeShaderPackage::new(
            shader,
            metadata.kernels.clone(),
            metadata.uniforms.clone(),
            metadata.storage_buffers.clone(),
            metadata.uniform_buffers.clone(),
            metadata.textures.clone(),
            metadata.uniform_size,
        )
        .map_err(|error| error.to_string())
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
        Self {
            reason: reason.into(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg(feature = "compute")]
fn validate_metadata(
    kernels: &[ComputeKernelDescriptor],
    uniforms: &[ComputeUniformField],
    storage_buffers: &[ComputeStorageBufferLayout],
    uniform_buffers: &[ComputeUniformLayout],
    textures: &[ComputeTextureLayout],
    uniform_size: usize,
) -> Result<(), ShaderCodecError> {
    if kernels.is_empty() {
        return Err(ShaderCodecError::new(
            "compute metadata contains no kernels",
        ));
    }
    let mut kernel_names = HashSet::new();
    for kernel in kernels {
        if kernel.name.is_empty()
            || kernel.workgroup_size.contains(&0)
            || !kernel_names.insert(&kernel.name)
        {
            return Err(ShaderCodecError::new(
                "compute metadata contains an invalid kernel",
            ));
        }
    }

    let mut names = HashSet::new();
    let mut bindings = HashSet::new();
    for (name, binding) in storage_buffers
        .iter()
        .map(|value| (&value.name, value.binding))
        .chain(
            uniform_buffers
                .iter()
                .map(|value| (&value.name, value.binding)),
        )
        .chain(textures.iter().map(|value| (&value.name, value.binding)))
    {
        if name.is_empty() || !names.insert(name) || !bindings.insert(binding) {
            return Err(ShaderCodecError::new(
                "compute metadata contains an invalid or duplicate binding",
            ));
        }
    }
    for kernel in kernels {
        let mut active = HashSet::new();
        if kernel
            .bindings
            .iter()
            .any(|binding| !bindings.contains(binding) || !active.insert(*binding))
        {
            return Err(ShaderCodecError::new(
                "compute kernel references an invalid binding",
            ));
        }
    }

    if !uniform_buffers.is_empty() && uniform_size == 0 {
        return Err(ShaderCodecError::new(
            "compute uniform buffer has zero size",
        ));
    }
    let mut uniform_names = HashSet::new();
    let mut uniform_ranges = Vec::with_capacity(uniforms.len());
    for uniform in uniforms {
        let valid_range = uniform.size > 0
            && uniform
                .offset
                .checked_add(uniform.size)
                .is_some_and(|end| end <= uniform_size);
        if uniform.name.is_empty() || !valid_range || !uniform_names.insert(&uniform.name) {
            return Err(ShaderCodecError::new(
                "compute metadata contains an invalid uniform field",
            ));
        }
        uniform_ranges.push((uniform.offset, uniform.offset + uniform.size, &uniform.name));
    }
    uniform_ranges.sort_by_key(|range| range.0);
    for pair in uniform_ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(ShaderCodecError::new(format!(
                "compute uniform fields '{}' and '{}' overlap",
                pair[0].2, pair[1].2
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/asset/mod.rs"]
mod tests;
