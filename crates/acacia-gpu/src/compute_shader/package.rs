//! The baked form of a compute shader: its compiled package and the kernels
//! and inputs reflected from it, checked as they are put together.

use std::collections::HashSet;

use acacia_rhi::{ShaderStage, TextureSampleClass};
use thiserror::Error;

use crate::api::ShaderArtifactPackage;
use crate::engine::texture_format_supports_storage;
use crate::texture_format::TextureFormat;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeStorageBufferLayout {
    pub name: String,
    pub binding: u32,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeUniformLayout {
    pub name: String,
    pub binding: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeTextureLayout {
    pub name: String,
    pub binding: u32,
    pub sample_type: TextureSampleClass,
}

/// A write-only 2D storage texture binding: the dispatch binds a
/// single-sample texture of exactly `format` to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeStorageTextureLayout {
    pub name: String,
    pub binding: u32,
    pub format: TextureFormat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeKernelDescriptor {
    pub name: String,
    pub workgroup_size: [u32; 3],
    pub bindings: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeUniformField {
    pub name: String,
    pub offset: usize,
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeShaderMetadata {
    kernels: Vec<ComputeKernelDescriptor>,
    uniforms: Vec<ComputeUniformField>,
    storage_buffers: Vec<ComputeStorageBufferLayout>,
    uniform_buffers: Vec<ComputeUniformLayout>,
    textures: Vec<ComputeTextureLayout>,
    storage_textures: Vec<ComputeStorageTextureLayout>,
    uniform_size: usize,
}

impl ComputeShaderMetadata {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kernels: Vec<ComputeKernelDescriptor>,
        uniforms: Vec<ComputeUniformField>,
        storage_buffers: Vec<ComputeStorageBufferLayout>,
        uniform_buffers: Vec<ComputeUniformLayout>,
        textures: Vec<ComputeTextureLayout>,
        storage_textures: Vec<ComputeStorageTextureLayout>,
        uniform_size: usize,
    ) -> Result<Self, ComputeShaderPackageError> {
        validate_compute_metadata(
            &kernels,
            &uniforms,
            &storage_buffers,
            &uniform_buffers,
            &textures,
            &storage_textures,
            uniform_size,
        )?;
        Ok(Self {
            kernels,
            uniforms,
            storage_buffers,
            uniform_buffers,
            textures,
            storage_textures,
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

    pub fn storage_textures(&self) -> &[ComputeStorageTextureLayout] {
        &self.storage_textures
    }

    pub fn uniform_size(&self) -> usize {
        self.uniform_size
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeShaderPackage {
    pub(super) shader: ShaderArtifactPackage,
    metadata: ComputeShaderMetadata,
}

impl ComputeShaderPackage {
    pub fn new(
        shader: ShaderArtifactPackage,
        metadata: ComputeShaderMetadata,
    ) -> Result<Self, ComputeShaderPackageError> {
        for kernel in metadata.kernels() {
            if !shader
                .entries()
                .iter()
                .any(|entry| entry.stage == ShaderStage::Compute && entry.name == kernel.name)
            {
                return Err(ComputeShaderPackageError::MissingEntryPoint {
                    name: kernel.name.clone(),
                });
            }
        }
        Ok(Self { shader, metadata })
    }

    pub fn shader(&self) -> &ShaderArtifactPackage {
        &self.shader
    }

    pub fn metadata(&self) -> &ComputeShaderMetadata {
        &self.metadata
    }

    pub fn kernels(&self) -> &[ComputeKernelDescriptor] {
        self.metadata.kernels()
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ComputeShaderPackageError {
    #[error("compute package has no kernels")]
    MissingKernel,
    #[error("compute kernel '{name}' has an invalid declaration")]
    InvalidKernel { name: String },
    #[error("compute kernel '{name}' has no matching shader entry point")]
    MissingEntryPoint { name: String },
    #[error("compute package contains duplicate name '{name}'")]
    DuplicateName { name: String },
    #[error("compute package contains duplicate binding {binding}")]
    DuplicateBinding { binding: u32 },
    #[error("compute binding '{name}' has an invalid declaration")]
    InvalidBinding { name: String },
    #[error("compute texture '{name}' has unsupported sample type {sample_type:?}")]
    UnsupportedTextureSampleType {
        name: String,
        sample_type: TextureSampleClass,
    },
    #[error("compute storage texture '{name}' has format {format:?}, which not every backend can bind for storage")]
    UnsupportedStorageTextureFormat { name: String, format: TextureFormat },
    #[error("compute kernel '{kernel}' references unknown binding {binding}")]
    UnknownKernelBinding { kernel: String, binding: u32 },
    #[error("compute uniform '{name}' is outside the {uniform_size}-byte uniform block")]
    InvalidUniformRange { name: String, uniform_size: usize },
    #[error("compute uniform fields '{first}' and '{second}' overlap")]
    OverlappingUniforms { first: String, second: String },
    #[error("compute package declares a uniform binding without uniform data")]
    EmptyUniformBlock,
}

#[allow(clippy::too_many_arguments)]
fn validate_compute_metadata(
    kernels: &[ComputeKernelDescriptor],
    uniforms: &[ComputeUniformField],
    storage_buffers: &[ComputeStorageBufferLayout],
    uniform_buffers: &[ComputeUniformLayout],
    textures: &[ComputeTextureLayout],
    storage_textures: &[ComputeStorageTextureLayout],
    uniform_size: usize,
) -> Result<(), ComputeShaderPackageError> {
    if kernels.is_empty() {
        return Err(ComputeShaderPackageError::MissingKernel);
    }

    let mut kernel_names = HashSet::new();
    for kernel in kernels {
        if kernel.name.is_empty() || kernel.workgroup_size.contains(&0) || !kernel_names.insert(kernel.name.clone()) {
            return Err(ComputeShaderPackageError::InvalidKernel {
                name: kernel.name.clone(),
            });
        }
    }
    for texture in textures {
        if texture.sample_type == TextureSampleClass::Depth {
            return Err(ComputeShaderPackageError::UnsupportedTextureSampleType {
                name: texture.name.clone(),
                sample_type: texture.sample_type,
            });
        }
    }
    for texture in storage_textures {
        if !texture_format_supports_storage(texture.format) {
            return Err(ComputeShaderPackageError::UnsupportedStorageTextureFormat {
                name: texture.name.clone(),
                format: texture.format,
            });
        }
    }

    let mut binding_names = HashSet::new();
    let mut bindings = HashSet::new();
    for (name, binding) in storage_buffers
        .iter()
        .map(|value| (&value.name, value.binding))
        .chain(uniform_buffers.iter().map(|value| (&value.name, value.binding)))
        .chain(textures.iter().map(|value| (&value.name, value.binding)))
        .chain(storage_textures.iter().map(|value| (&value.name, value.binding)))
    {
        if name.is_empty() {
            return Err(ComputeShaderPackageError::InvalidBinding { name: name.clone() });
        }
        if !binding_names.insert(name.clone()) {
            return Err(ComputeShaderPackageError::DuplicateName { name: name.clone() });
        }
        if !bindings.insert(binding) {
            return Err(ComputeShaderPackageError::DuplicateBinding { binding });
        }
    }

    for kernel in kernels {
        let mut kernel_bindings = HashSet::new();
        for &binding in &kernel.bindings {
            if !bindings.contains(&binding) {
                return Err(ComputeShaderPackageError::UnknownKernelBinding {
                    kernel: kernel.name.clone(),
                    binding,
                });
            }
            if !kernel_bindings.insert(binding) {
                return Err(ComputeShaderPackageError::InvalidKernel {
                    name: kernel.name.clone(),
                });
            }
        }
    }

    if !uniform_buffers.is_empty() && uniform_size == 0 {
        return Err(ComputeShaderPackageError::EmptyUniformBlock);
    }
    // A script names a uniform field and a resource the same way, so a field
    // may share only the name of the uniform block, which no setter binds.
    let resource_names: HashSet<_> = storage_buffers
        .iter()
        .map(|value| &value.name)
        .chain(textures.iter().map(|value| &value.name))
        .chain(storage_textures.iter().map(|value| &value.name))
        .collect();
    let mut uniform_names = HashSet::new();
    for uniform in uniforms {
        let valid_range = uniform.size > 0
            && uniform
                .offset
                .checked_add(uniform.size)
                .is_some_and(|end| end <= uniform_size);
        if uniform.name.is_empty() || !valid_range {
            return Err(ComputeShaderPackageError::InvalidUniformRange {
                name: uniform.name.clone(),
                uniform_size,
            });
        }
        if !uniform_names.insert(uniform.name.clone()) || resource_names.contains(&uniform.name) {
            return Err(ComputeShaderPackageError::DuplicateName {
                name: uniform.name.clone(),
            });
        }
    }
    for (index, first) in uniforms.iter().enumerate() {
        let first_end = first.offset + first.size;
        for second in &uniforms[index + 1..] {
            let second_end = second.offset + second.size;
            if first.offset < second_end && second.offset < first_end {
                return Err(ComputeShaderPackageError::OverlappingUniforms {
                    first: first.name.clone(),
                    second: second.name.clone(),
                });
            }
        }
    }
    Ok(())
}
