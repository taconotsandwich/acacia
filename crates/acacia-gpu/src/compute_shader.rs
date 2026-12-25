pub mod dispatch;

use std::collections::{HashMap, HashSet};

use acacia_ecs::Resource;
use thiserror::Error;

use acacia_rhi::{Handle, ShaderStage, TextureFormat as RhiTextureFormat, TextureSampleClass};

use crate::api::ShaderArtifactPackage;
use crate::bind_group_store::BindGroupStore;
use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::dropped_handles::DroppedHandles;
use crate::engine::texture_format_supports_storage;
use crate::error::GpuError;
use crate::handle::{GpuBindGroupLayoutId, GpuBufferId, GpuComputePipelineId, GpuShaderModuleId};
use crate::pipeline_cache::PipelineCache;
use crate::shader_module_store::ShaderModuleStore;
use crate::slot_map::SlotMap;
use crate::texture_format::TextureFormat;

/// Data for a loaded compute shader.
pub struct ComputeShaderEntry {
    pub package: ComputeShaderPackage,
    pub module: Option<GpuShaderModuleId>,
    pub kernels: Vec<ComputeKernel>,
    /// Uniform buffer: name -> (offset, size) for scalar parameters.
    pub uniforms: HashMap<String, (usize, usize)>,
    /// CPU-side uniform data, flushed to GPU before dispatch.
    pub uniform_data: Vec<u8>,
    /// Buffer bindings: name -> buffer handle bits (set via FFI, consumed by render system).
    pub buffer_bindings: HashMap<String, u64>,
    /// Texture bindings: name -> texture handle bits (set via FFI, consumed by render system).
    pub texture_bindings: HashMap<String, u64>,
    /// Storage texture bindings: name -> render texture handle bits, written
    /// by the dispatch.
    pub storage_texture_bindings: HashMap<String, u64>,
    /// Parsed group-0 storage buffer binding declarations.
    pub storage_buffer_layouts: Vec<ComputeStorageBufferLayout>,
    /// Parsed group-0 uniform buffer binding declarations.
    pub uniform_layouts: Vec<ComputeUniformLayout>,
    /// Parsed group-0 sampled texture binding declarations.
    pub texture_layouts: Vec<ComputeTextureLayout>,
    /// Parsed group-0 write-only storage texture binding declarations.
    pub storage_texture_layouts: Vec<ComputeStorageTextureLayout>,
    /// True when the CPU uniform data must be uploaded before dispatch.
    pub uniform_dirty: bool,
    /// GPU-side uniform buffer, created lazily when a dispatch needs it.
    pub uniform_buffer: Option<GpuBufferId>,
    /// `(binding, reason)` errors already logged for this shader so a dispatch
    /// failure that repeats across frames is logged once.
    reported_errors: HashSet<(String, String)>,
}

pub type ComputeShaderHandle = Handle<ComputeShaderEntry>;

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

pub struct ComputeKernel {
    pub name: String,
    pub workgroup_size: [u32; 3],
    pub bindings: Vec<u32>,
    /// Bind group layout created lazily from parsed shader bindings.
    pub bind_group_layout: Option<GpuBindGroupLayoutId>,
    /// Pipeline handle created lazily on first dispatch.
    pub pipeline: Option<GpuComputePipelineId>,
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
    shader: ShaderArtifactPackage,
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

#[derive(Debug, Error)]
pub enum ComputeDispatchError {
    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("compute shader has no GPU shader module")]
    MissingShaderModule,

    #[error("invalid compute kernel index")]
    InvalidKernelIndex,

    #[error("dispatch workgroup counts must be positive")]
    EmptyGroupCount,

    #[error("missing compute buffer binding '{name}'")]
    MissingBufferBinding { name: String },

    #[error("missing texture binding '{name}'")]
    MissingTextureBinding { name: String },

    #[error("invalid compute buffer handle for binding '{name}'")]
    InvalidBufferHandle { name: String },

    #[error("invalid runtime texture handle for binding '{name}'")]
    InvalidTextureHandle { name: String },

    #[error("missing storage texture binding '{name}'")]
    MissingStorageTextureBinding { name: String },

    #[error("invalid render texture handle for storage texture binding '{name}'")]
    InvalidStorageTextureHandle { name: String },

    #[error("storage texture binding '{name}' takes a single-sample texture")]
    MultisampledStorageTexture { name: String },

    #[error("storage texture binding '{name}' declares {expected:?}, but the texture is {found:?}")]
    StorageTextureFormatMismatch {
        name: String,
        expected: RhiTextureFormat,
        found: RhiTextureFormat,
    },

    #[error("uniform binding '{name}' has no parsed uniform data")]
    EmptyUniformData { name: String },

    #[error("duplicate compute binding index {binding}")]
    DuplicateBinding { binding: u32 },

    #[error("unsupported compute binding '{name}': {reason}")]
    UnsupportedBinding { name: String, reason: String },

    #[error("invalid indirect arguments compute buffer handle")]
    InvalidIndirectBuffer,

    #[error("indirect dispatch reads a compute buffer that is not IndirectArguments")]
    IndirectBufferNotIndirectArguments,

    #[error("indirect arguments offset {offset} is not a multiple of 4")]
    MisalignedIndirectOffset { offset: u64 },

    #[error("indirect arguments at offset {offset} do not fit in a {size}-byte buffer")]
    IndirectArgumentsOutOfRange { offset: u64, size: u64 },

    #[error("GPU error during compute dispatch: {0}")]
    Gpu(#[from] GpuError),
}

/// Why a compute shader parameter could not be set.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ComputeParameterError {
    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("compute shader has no parameter '{name}' of that size")]
    ParameterNotFound { name: String },

    #[error("compute shader parameter values must be finite")]
    NonFiniteValue,
}

/// Registry for compute shaders, backed by a generational slot map.
pub struct ComputeShaderRegistry {
    shaders: SlotMap<ComputeShaderEntry>,
    dropped: DroppedHandles<ComputeShaderEntry>,
    /// Dead shader handles already logged, bounded to avoid unbounded growth.
    reported_invalid_shaders: HashSet<u64>,
}

/// Cap on remembered dead shader handles logged by [`ComputeShaderRegistry::record_dispatch_error`].
const MAX_REPORTED_INVALID_SHADERS: usize = 1024;

impl Resource for ComputeShaderRegistry {}

impl ComputeShaderRegistry {
    pub fn new() -> Self {
        Self {
            shaders: SlotMap::new("compute_shader"),
            dropped: DroppedHandles::new(),
            reported_invalid_shaders: HashSet::new(),
        }
    }

    pub fn register_package(&mut self, package: ComputeShaderPackage) -> ComputeShaderHandle {
        self.insert_entry(package, None)
    }

    /// Create `package`'s shader module and register the package with it.
    pub fn load_package(
        &mut self,
        package: ComputeShaderPackage,
        gpu: &GpuDevice,
        shader_modules: &mut ShaderModuleStore,
    ) -> Result<ComputeShaderHandle, GpuError> {
        let module = shader_modules.create(gpu, "compute_shader", package.shader())?;
        Ok(self.insert_entry(package, Some(module)))
    }

    fn insert_entry(
        &mut self,
        package: ComputeShaderPackage,
        module: Option<GpuShaderModuleId>,
    ) -> ComputeShaderHandle {
        let metadata = package.metadata();
        let kernels = metadata
            .kernels()
            .iter()
            .map(|kernel| ComputeKernel {
                name: kernel.name.clone(),
                workgroup_size: kernel.workgroup_size,
                bindings: kernel.bindings.clone(),
                bind_group_layout: None,
                pipeline: None,
            })
            .collect();
        let uniforms = metadata
            .uniforms()
            .iter()
            .map(|field| (field.name.clone(), (field.offset, field.size)))
            .collect();
        let storage_buffer_layouts = metadata.storage_buffers().to_vec();
        let uniform_layouts = metadata.uniform_buffers().to_vec();
        let texture_layouts = metadata.textures().to_vec();
        let storage_texture_layouts = metadata.storage_textures().to_vec();
        let uniform_size = metadata.uniform_size();

        let entry = ComputeShaderEntry {
            package,
            module,
            kernels,
            uniforms,
            uniform_data: vec![0u8; uniform_size],
            buffer_bindings: HashMap::new(),
            texture_bindings: HashMap::new(),
            storage_texture_bindings: HashMap::new(),
            storage_buffer_layouts,
            uniform_layouts,
            texture_layouts,
            storage_texture_layouts,
            uniform_dirty: uniform_size > 0,
            uniform_buffer: None,
            reported_errors: HashSet::new(),
        };
        self.shaders.insert(entry)
    }

    /// The list an owner that cannot reach the registry pushes its shader's
    /// handle onto as it drops; `GpuComputePlugin` destroys those shaders
    /// after the frame's dispatches.
    pub fn dropped_handles(&self) -> DroppedHandles<ComputeShaderEntry> {
        self.dropped.clone()
    }

    /// Find a kernel index by entry point name.
    pub fn find_kernel(&self, handle: ComputeShaderHandle, name: &str) -> Option<usize> {
        let entry = self.shaders.get(handle).ok()?;
        entry.kernels.iter().position(|k| k.name == name)
    }

    /// Set the scalar float parameter `name`, which must be finite.
    pub fn set_float(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        value: f32,
    ) -> Result<(), ComputeParameterError> {
        if !value.is_finite() {
            return Err(ComputeParameterError::NonFiniteValue);
        }
        self.write_uniform(handle, name, &value.to_le_bytes())
    }

    /// Set the scalar int parameter `name`.
    pub fn set_int(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        value: i32,
    ) -> Result<(), ComputeParameterError> {
        self.write_uniform(handle, name, &value.to_le_bytes())
    }

    /// Set the vec4 parameter `name`, whose components must be finite.
    pub fn set_vector(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        value: [f32; 4],
    ) -> Result<(), ComputeParameterError> {
        if !value.iter().all(|component| component.is_finite()) {
            return Err(ComputeParameterError::NonFiniteValue);
        }
        let mut bytes = [0u8; 16];
        for (chunk, component) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(value) {
            chunk.copy_from_slice(&component.to_le_bytes());
        }
        self.write_uniform(handle, name, &bytes)
    }

    /// Write `bytes` at the start of uniform `name`, which must hold at least
    /// that many bytes inside the uniform data.
    fn write_uniform(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        bytes: &[u8],
    ) -> Result<(), ComputeParameterError> {
        let entry = self
            .shaders
            .get_mut(handle)
            .map_err(|_| ComputeParameterError::InvalidShaderHandle)?;
        let Some(&(offset, size)) = entry.uniforms.get(name) else {
            return Err(ComputeParameterError::ParameterNotFound { name: name.to_string() });
        };
        let end = offset + bytes.len();
        if size < bytes.len() || end > entry.uniform_data.len() {
            return Err(ComputeParameterError::ParameterNotFound { name: name.to_string() });
        }
        entry.uniform_data[offset..end].copy_from_slice(bytes);
        entry.uniform_dirty = true;
        Ok(())
    }

    /// Destroy a compute shader, returning true if it existed.
    pub fn destroy(&mut self, handle: ComputeShaderHandle) -> bool {
        self.shaders.remove(handle).is_ok()
    }

    /// Destroy a compute shader and its GPU shader module, if one exists.
    pub fn destroy_with_modules(
        &mut self,
        handle: ComputeShaderHandle,
        shader_modules: &mut ShaderModuleStore,
        pipelines: Option<&mut PipelineCache>,
    ) -> bool {
        self.destroy_with_gpu_resources(handle, shader_modules, None, None, pipelines)
    }

    /// Destroy a compute shader and any GPU resources owned by the shader entry.
    pub fn destroy_with_gpu_resources(
        &mut self,
        handle: ComputeShaderHandle,
        shader_modules: &mut ShaderModuleStore,
        bind_groups: Option<&mut BindGroupStore>,
        buffers: Option<&mut BufferStore>,
        pipelines: Option<&mut PipelineCache>,
    ) -> bool {
        let Ok(entry) = self.shaders.remove(handle) else {
            return false;
        };
        if let Some(module) = entry.module {
            if let Some(pipelines) = pipelines {
                pipelines.invalidate_shader(&[module]);
            }
            let _ = shader_modules.destroy(module);
        }
        if let Some(buffer_store) = buffers
            && let Some(buffer) = entry.uniform_buffer
        {
            let _ = buffer_store.destroy(buffer);
        }
        if let Some(bind_group_store) = bind_groups {
            for kernel in &entry.kernels {
                if let Some(layout) = kernel.bind_group_layout {
                    let _ = bind_group_store.destroy_layout(layout);
                }
            }
        }
        true
    }

    /// Get an immutable reference to a compute shader entry.
    pub fn get(&self, handle: ComputeShaderHandle) -> Option<&ComputeShaderEntry> {
        self.shaders.get(handle).ok()
    }

    /// Get a mutable reference to a compute shader entry.
    pub fn get_mut(&mut self, handle: ComputeShaderHandle) -> Option<&mut ComputeShaderEntry> {
        self.shaders.get_mut(handle).ok()
    }

    /// Bind a compute buffer to a shader by name (recorded for later GPU dispatch).
    /// Returns `true` on success, `false` for invalid handle.
    pub fn set_buffer_binding(&mut self, handle: ComputeShaderHandle, name: &str, buffer_handle_bits: u64) -> bool {
        let entry = match self.shaders.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        entry.buffer_bindings.insert(name.to_string(), buffer_handle_bits);
        true
    }

    /// Bind a texture to a shader by name (recorded for later GPU dispatch).
    /// Returns `true` on success, `false` for invalid handle.
    pub fn set_texture_binding(&mut self, handle: ComputeShaderHandle, name: &str, texture_handle_bits: u64) -> bool {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return false;
        };
        if !entry.texture_layouts.iter().any(|layout| layout.name == name) {
            return false;
        }
        entry.texture_bindings.insert(name.to_string(), texture_handle_bits);
        true
    }

    /// Bind the render texture `render_texture_bits` to the storage texture
    /// binding `name` (recorded for later GPU dispatch, which writes it).
    /// Returns `false` for an invalid handle or a name that is not a storage
    /// texture binding of the shader.
    pub fn set_storage_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        render_texture_bits: u64,
    ) -> bool {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return false;
        };
        if !entry.storage_texture_layouts.iter().any(|layout| layout.name == name) {
            return false;
        }
        entry
            .storage_texture_bindings
            .insert(name.to_string(), render_texture_bits);
        true
    }

    /// Returns the number of kernels for a shader, or 0 for invalid handles.
    pub fn kernel_count(&self, handle: ComputeShaderHandle) -> usize {
        self.shaders.get(handle).map(|e| e.kernels.len()).unwrap_or(0)
    }

    /// Checks that `handle` is a live shader with kernel `kernel_index` and
    /// that every binding the kernel uses has been set, as every dispatch
    /// must be before it is queued.
    pub fn check_kernel(&self, handle: ComputeShaderHandle, kernel_index: usize) -> Result<(), ComputeDispatchError> {
        let entry = self
            .shaders
            .get(handle)
            .map_err(|_| ComputeDispatchError::InvalidShaderHandle)?;
        let kernel = entry
            .kernels
            .get(kernel_index)
            .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
        let active_bindings = &kernel.bindings;
        for layout in &entry.storage_buffer_layouts {
            if active_bindings.contains(&layout.binding) && !entry.buffer_bindings.contains_key(&layout.name) {
                return Err(ComputeDispatchError::MissingBufferBinding {
                    name: layout.name.clone(),
                });
            }
        }
        for layout in &entry.texture_layouts {
            if active_bindings.contains(&layout.binding) && !entry.texture_bindings.contains_key(&layout.name) {
                return Err(ComputeDispatchError::MissingTextureBinding {
                    name: layout.name.clone(),
                });
            }
        }
        for layout in &entry.storage_texture_layouts {
            if active_bindings.contains(&layout.binding) && !entry.storage_texture_bindings.contains_key(&layout.name) {
                return Err(ComputeDispatchError::MissingStorageTextureBinding {
                    name: layout.name.clone(),
                });
            }
        }
        Ok(())
    }

    /// Record a dispatch error for `handle`. Returns `true` the first time
    /// this `(shader, binding, reason)` pair is seen so the caller logs it
    /// once rather than every frame.
    pub(crate) fn record_dispatch_error(&mut self, handle: ComputeShaderHandle, error: &ComputeDispatchError) -> bool {
        let key = dispatch_error_key(error);
        match self.shaders.get_mut(handle) {
            Ok(entry) => entry.reported_errors.insert(key),
            Err(_) => {
                let raw = handle.value();
                if self.reported_invalid_shaders.contains(&raw) {
                    return false;
                }
                if self.reported_invalid_shaders.len() >= MAX_REPORTED_INVALID_SHADERS {
                    self.reported_invalid_shaders.clear();
                }
                self.reported_invalid_shaders.insert(raw)
            }
        }
    }
}

fn dispatch_error_key(error: &ComputeDispatchError) -> (String, String) {
    match error {
        ComputeDispatchError::InvalidShaderHandle => (String::new(), "invalid_shader_handle".to_string()),
        ComputeDispatchError::MissingShaderModule => (String::new(), "missing_shader_module".to_string()),
        ComputeDispatchError::InvalidKernelIndex => (String::new(), "invalid_kernel_index".to_string()),
        ComputeDispatchError::EmptyGroupCount => (String::new(), "empty_group_count".to_string()),
        ComputeDispatchError::MissingBufferBinding { name } => (name.clone(), "missing_buffer_binding".to_string()),
        ComputeDispatchError::MissingTextureBinding { name } => (name.clone(), "missing_texture_binding".to_string()),
        ComputeDispatchError::InvalidBufferHandle { name } => (name.clone(), "invalid_buffer_handle".to_string()),
        ComputeDispatchError::InvalidTextureHandle { name } => (name.clone(), "invalid_texture_handle".to_string()),
        ComputeDispatchError::MissingStorageTextureBinding { name } => {
            (name.clone(), "missing_storage_texture_binding".to_string())
        }
        ComputeDispatchError::InvalidStorageTextureHandle { name } => {
            (name.clone(), "invalid_storage_texture_handle".to_string())
        }
        ComputeDispatchError::MultisampledStorageTexture { name } => {
            (name.clone(), "multisampled_storage_texture".to_string())
        }
        ComputeDispatchError::StorageTextureFormatMismatch { name, expected, found } => (
            name.clone(),
            format!("storage_texture_format_mismatch:{expected:?}:{found:?}"),
        ),
        ComputeDispatchError::EmptyUniformData { name } => (name.clone(), "empty_uniform_data".to_string()),
        ComputeDispatchError::DuplicateBinding { binding } => (binding.to_string(), "duplicate_binding".to_string()),
        ComputeDispatchError::UnsupportedBinding { name, reason } => (name.clone(), reason.clone()),
        ComputeDispatchError::InvalidIndirectBuffer => (String::new(), "invalid_indirect_buffer".to_string()),
        ComputeDispatchError::IndirectBufferNotIndirectArguments => {
            (String::new(), "indirect_buffer_not_indirect_arguments".to_string())
        }
        ComputeDispatchError::MisalignedIndirectOffset { .. } => {
            (String::new(), "misaligned_indirect_offset".to_string())
        }
        ComputeDispatchError::IndirectArgumentsOutOfRange { .. } => {
            (String::new(), "indirect_arguments_out_of_range".to_string())
        }
        ComputeDispatchError::Gpu(gpu_error) => (String::new(), gpu_error.to_string()),
    }
}

impl Default for ComputeShaderRegistry {
    fn default() -> Self {
        Self::new()
    }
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
        if !uniform_names.insert(uniform.name.clone()) {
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

#[cfg(test)]
#[path = "tests/compute_shader/mod.rs"]
mod tests;
