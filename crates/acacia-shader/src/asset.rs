mod codec;

#[cfg(feature = "compute")]
use std::collections::HashSet;
use std::fmt;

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
    ) -> Result<Self, ShaderAssetCodecError> {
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
pub struct ShaderAsset {
    key: VariantKey,
    #[cfg(feature = "compute")]
    compute: Option<ComputeShaderMetadata>,
}

impl ShaderAsset {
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
    pub fn encode(&self) -> Result<Vec<u8>, ShaderAssetCodecError> {
        codec::encode(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ShaderAssetCodecError> {
        codec::decode(bytes)
    }
}

impl Resource for ShaderAsset {}
impl Asset for ShaderAsset {}

pub struct ShaderAssetLoader;

impl AssetLoader for ShaderAssetLoader {
    type Asset = ShaderAsset;

    fn load(&self, bytes: &[u8], _context: &mut LoadContext) -> Result<ShaderAsset, AssetError> {
        ShaderAsset::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["wgsl"]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShaderAssetCodecError {
    reason: String,
}

impl ShaderAssetCodecError {
    pub(crate) fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ShaderAssetCodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid baked shader asset: {}", self.reason)
    }
}

impl std::error::Error for ShaderAssetCodecError {}

#[allow(clippy::too_many_arguments)]
#[cfg(feature = "compute")]
fn validate_metadata(
    kernels: &[ComputeKernelDescriptor],
    uniforms: &[ComputeUniformField],
    storage_buffers: &[ComputeStorageBufferLayout],
    uniform_buffers: &[ComputeUniformLayout],
    textures: &[ComputeTextureLayout],
    uniform_size: usize,
) -> Result<(), ShaderAssetCodecError> {
    if kernels.is_empty() {
        return Err(ShaderAssetCodecError::new(
            "compute metadata contains no kernels",
        ));
    }
    let mut kernel_names = HashSet::new();
    for kernel in kernels {
        if kernel.name.is_empty()
            || kernel.workgroup_size.contains(&0)
            || !kernel_names.insert(&kernel.name)
        {
            return Err(ShaderAssetCodecError::new(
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
            return Err(ShaderAssetCodecError::new(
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
            return Err(ShaderAssetCodecError::new(
                "compute kernel references an invalid binding",
            ));
        }
    }

    if !uniform_buffers.is_empty() && uniform_size == 0 {
        return Err(ShaderAssetCodecError::new(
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
            return Err(ShaderAssetCodecError::new(
                "compute metadata contains an invalid uniform field",
            ));
        }
        uniform_ranges.push((uniform.offset, uniform.offset + uniform.size, &uniform.name));
    }
    uniform_ranges.sort_by_key(|range| range.0);
    for pair in uniform_ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(ShaderAssetCodecError::new(format!(
                "compute uniform fields '{}' and '{}' overlap",
                pair[0].2, pair[1].2
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn fixture() -> ShaderAsset {
        let key = VariantKey::new("project://shader", BTreeSet::new());
        #[cfg(not(feature = "compute"))]
        {
            ShaderAsset::new(key)
        }
        #[cfg(feature = "compute")]
        {
            ShaderAsset::with_compute(
                key,
                ComputeShaderMetadata::new(
                    vec![ComputeKernelDescriptor {
                        name: "main".to_string(),
                        workgroup_size: [8, 4, 1],
                        bindings: vec![0],
                    }],
                    Vec::new(),
                    vec![ComputeStorageBufferLayout {
                        name: "values".to_string(),
                        binding: 0,
                        read_only: false,
                    }],
                    Vec::new(),
                    Vec::new(),
                    0,
                )
                .unwrap(),
            )
        }
    }

    #[test]
    fn baked_shader_asset_round_trips() {
        let asset = fixture();
        assert_eq!(
            ShaderAsset::decode(&asset.encode().unwrap()).unwrap(),
            asset
        );
    }

    #[test]
    fn raw_wgsl_is_not_a_baked_shader_asset() {
        assert!(ShaderAsset::decode(b"@compute fn main() {}").is_err());
    }

    #[cfg(not(feature = "compute"))]
    #[test]
    fn base_decoder_rejects_compute_metadata() {
        let mut encoded = fixture().encode().unwrap();
        *encoded.last_mut().unwrap() = 1;
        let error = ShaderAsset::decode(&encoded).unwrap_err();
        assert!(error.to_string().contains("compute capability"));
    }

    #[cfg(feature = "compute")]
    #[test]
    fn overlapping_uniform_metadata_is_rejected() {
        let error = ComputeShaderMetadata::new(
            vec![ComputeKernelDescriptor {
                name: "main".to_string(),
                workgroup_size: [1, 1, 1],
                bindings: vec![0],
            }],
            vec![
                ComputeUniformField {
                    name: "first".to_string(),
                    offset: 0,
                    size: 8,
                },
                ComputeUniformField {
                    name: "second".to_string(),
                    offset: 4,
                    size: 8,
                },
            ],
            Vec::new(),
            vec![ComputeUniformLayout {
                name: "parameters".to_string(),
                binding: 0,
            }],
            Vec::new(),
            16,
        )
        .unwrap_err();

        assert!(error.to_string().contains("overlap"));
    }
}
