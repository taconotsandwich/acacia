mod bindings;
pub mod dispatch;

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::TextureRef;
use acacia_ecs::Resource;
use thiserror::Error;

use acacia_rhi::{Handle, ShaderStage, TextureFormat as RhiTextureFormat, TextureSampleClass};

use crate::api::ShaderArtifactPackage;
use crate::bind_group_store::BindGroupStore;
use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use crate::engine::texture_format_supports_storage;
use crate::error::GpuError;
use crate::handle::{GpuBindGroupLayoutId, GpuBufferId, GpuComputePipelineId, GpuShaderModuleId, GpuTextureId};
use crate::pipeline_cache::PipelineCache;
use crate::render_texture::RenderTextureEntry;
use crate::shader_module_store::ShaderModuleStore;
use crate::slot_map::SlotMap;
use crate::texture_format::TextureFormat;
use crate::texture_store::TextureStore;

use bindings::dispatch_error_key;
pub use bindings::{ComputeBindingError, ComputeTextureBinding, check_set_storage_texture, check_set_texture};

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
    /// Sampled texture bindings: name -> reference plus resolved asset state.
    pub texture_bindings: HashMap<String, ComputeTextureBinding>,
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

    #[error("invalid texture handle for binding '{name}'")]
    InvalidTextureHandle { name: String },

    #[error("texture asset binding '{name}' is unresolved: {reason}")]
    TextureAssetUnresolved { name: String, reason: String },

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

static FINALIZERS: FinalizerRouter<ComputeShaderEntry> = FinalizerRouter::new();

/// Registry for compute shaders, backed by a generational slot map.
pub struct ComputeShaderRegistry {
    shaders: SlotMap<ComputeShaderEntry>,
    dropped: RegisteredDroppedHandles<ComputeShaderEntry>,
    /// Dead shader handles already logged, bounded to avoid unbounded growth.
    reported_invalid_shaders: HashSet<u64>,
    /// Bound asset or render-asset texture slots waiting for host resolution.
    pending_asset_queue: Vec<(ComputeShaderHandle, String)>,
    /// Uploaded asset textures replaced while a frame's dispatch may still run.
    retired_textures: Vec<GpuTextureId>,
}

/// Cap on remembered dead shader handles logged by [`ComputeShaderRegistry::record_dispatch_error`].
const MAX_REPORTED_INVALID_SHADERS: usize = 1024;

impl Resource for ComputeShaderRegistry {}

impl ComputeShaderRegistry {
    pub fn new() -> Self {
        let (dropped, first_gen, last_gen) = FINALIZERS.register();
        Self {
            shaders: SlotMap::with_generation_range("compute_shader", first_gen, last_gen),
            dropped,
            reported_invalid_shaders: HashSet::new(),
            pending_asset_queue: Vec::new(),
            retired_textures: Vec::new(),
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
        self.dropped.handles()
    }

    /// Queue `handle` for destruction on the registry that created it, safe to
    /// call from threads with no bound world (such as the CLR finalizer thread).
    pub fn queue_finalized(handle: ComputeShaderHandle) -> FinalizeOutcome {
        FINALIZERS.queue_drop(handle)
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
        let Ok(entry) = self.shaders.remove(handle) else {
            return false;
        };
        self.retire_entry_bindings(handle, entry, None);
        true
    }

    /// Destroy a compute shader and its GPU shader module, if one exists.
    pub fn destroy_with_modules(
        &mut self,
        handle: ComputeShaderHandle,
        shader_modules: &mut ShaderModuleStore,
        pipelines: Option<&mut PipelineCache>,
    ) -> bool {
        self.destroy_with_gpu_resources(handle, shader_modules, None, None, None, pipelines)
    }

    /// Destroy a compute shader and any GPU resources owned by the shader entry.
    pub fn destroy_with_gpu_resources(
        &mut self,
        handle: ComputeShaderHandle,
        shader_modules: &mut ShaderModuleStore,
        bind_groups: Option<&mut BindGroupStore>,
        buffers: Option<&mut BufferStore>,
        textures: Option<&mut TextureStore>,
        pipelines: Option<&mut PipelineCache>,
    ) -> bool {
        self.destroy_with_optional_gpu_resources(
            handle,
            Some(shader_modules),
            bind_groups,
            buffers,
            textures,
            pipelines,
        )
    }

    pub(crate) fn destroy_with_optional_gpu_resources(
        &mut self,
        handle: ComputeShaderHandle,
        shader_modules: Option<&mut ShaderModuleStore>,
        bind_groups: Option<&mut BindGroupStore>,
        buffers: Option<&mut BufferStore>,
        textures: Option<&mut TextureStore>,
        pipelines: Option<&mut PipelineCache>,
    ) -> bool {
        let Ok(entry) = self.shaders.remove(handle) else {
            return false;
        };
        if let Some(module) = entry.module {
            if let Some(pipelines) = pipelines {
                if let Some(shader_modules) = shader_modules.as_deref() {
                    pipelines.invalidate_shader(&[module], shader_modules);
                } else {
                    pipelines.invalidate_shader_handles(&[module]);
                }
            }
            if let Some(shader_modules) = shader_modules {
                let _ = shader_modules.destroy(module);
            }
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
        self.retire_entry_bindings(handle, entry, textures);
        true
    }

    fn retire_entry_bindings(
        &mut self,
        handle: ComputeShaderHandle,
        entry: ComputeShaderEntry,
        mut textures: Option<&mut TextureStore>,
    ) {
        if !self.pending_asset_queue.is_empty() {
            self.pending_asset_queue.retain(|(queued, _)| *queued != handle);
        }
        for (_, binding) in entry.texture_bindings {
            if binding.owns_resolved
                && let Some(id) = binding.resolved
            {
                if let Some(texture_store) = textures.as_deref_mut() {
                    let _ = texture_store.destroy(id);
                } else {
                    self.retired_textures.push(id);
                }
            }
        }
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

    /// Validate and bind `texture` to the sampled texture binding `name`.
    /// Leaves any previous binding intact when refused.
    pub fn set_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        texture: TextureRef,
    ) -> Result<(), ComputeBindingError> {
        check_set_texture(self.shaders.get(handle).ok(), name, texture)?;
        self.apply_set_texture(handle, name, texture);
        Ok(())
    }

    /// Apply a texture binding that passed [`check_set_texture`].
    pub fn apply_set_texture(&mut self, handle: ComputeShaderHandle, name: &str, texture: TextureRef) {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return;
        };
        if entry
            .texture_bindings
            .get(name)
            .is_some_and(|existing| existing.texture == texture)
        {
            return;
        }
        let binding = ComputeTextureBinding::new(texture);
        let is_pending = binding.is_pending_asset();
        if let Some(previous) = entry.texture_bindings.insert(name.to_string(), binding)
            && previous.owns_resolved
            && let Some(id) = previous.resolved
        {
            self.retired_textures.push(id);
        }
        if is_pending {
            if !self
                .pending_asset_queue
                .iter()
                .any(|(queued, queued_name)| *queued == handle && queued_name == name)
            {
                self.pending_asset_queue.push((handle, name.to_string()));
            }
        } else if !self.pending_asset_queue.is_empty() {
            self.pending_asset_queue
                .retain(|(queued, queued_name)| !(*queued == handle && queued_name == name));
        }
    }

    /// Validate and bind `render_texture` to the write-only storage texture
    /// binding `name`. Leaves any previous binding intact when refused.
    pub fn set_storage_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        render_texture: Handle<RenderTextureEntry>,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<(), ComputeBindingError> {
        check_set_storage_texture(self.shaders.get(handle).ok(), name, format, sample_count)?;
        self.apply_set_storage_texture(handle, name, render_texture);
        Ok(())
    }

    /// Apply a storage texture binding that passed [`check_set_storage_texture`].
    pub fn apply_set_storage_texture(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        render_texture: Handle<RenderTextureEntry>,
    ) {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return;
        };
        entry
            .storage_texture_bindings
            .insert(name.to_string(), render_texture.value());
    }

    /// Whether any shader holds a bound texture asset or render-texture asset
    /// still waiting for the host resolve system.
    pub fn has_pending_asset_textures(&self) -> bool {
        !self.pending_asset_queue.is_empty()
    }

    /// Pending `(shader, binding name, texture)` slots ordered deterministically
    /// by shader handle and binding name.
    pub fn collect_pending_asset_textures(&self) -> Vec<(ComputeShaderHandle, String, TextureRef)> {
        if self.pending_asset_queue.is_empty() {
            return Vec::new();
        }
        let mut pending = Vec::with_capacity(self.pending_asset_queue.len());
        for (handle, name) in &self.pending_asset_queue {
            if let Ok(entry) = self.shaders.get(*handle)
                && let Some(binding) = entry.texture_bindings.get(name)
                && binding.is_pending_asset()
            {
                pending.push((*handle, name.clone(), binding.texture));
            }
        }
        pending.sort_by(|a, b| a.0.value().cmp(&b.0.value()).then_with(|| a.1.cmp(&b.1)));
        pending
    }

    /// Store the GPU texture resolved for an asset binding if that binding
    /// still holds `expected`. Retires any previously owned uploaded texture.
    pub fn set_resolved_asset_texture(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        expected: TextureRef,
        gpu_texture: GpuTextureId,
        owns_texture: bool,
        keepalive: Option<Arc<dyn Any + Send + Sync>>,
    ) -> bool {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return false;
        };
        let Some(binding) = entry.texture_bindings.get_mut(name) else {
            return false;
        };
        if binding.texture != expected {
            return false;
        }
        if binding.owns_resolved
            && let Some(old) = binding.resolved.take()
            && old != gpu_texture
        {
            self.retired_textures.push(old);
        }
        binding.resolved = Some(gpu_texture);
        binding.owns_resolved = owns_texture;
        binding.asset_keepalive = keepalive;
        binding.resolve_error = None;
        binding.resolve_failed = false;
        self.pending_asset_queue
            .retain(|(queued, queued_name)| !(*queued == handle && queued_name == name));
        true
    }

    /// Record a resolve error for an asset binding if it still holds `expected`.
    /// When `permanent` is true the host stops retrying this binding until a
    /// different texture is bound. Keeps `keepalive` while loading when given.
    pub fn set_asset_texture_error(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        expected: TextureRef,
        reason: String,
        permanent: bool,
        keepalive: Option<Arc<dyn Any + Send + Sync>>,
    ) {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return;
        };
        let Some(binding) = entry.texture_bindings.get_mut(name) else {
            return;
        };
        if binding.texture != expected {
            return;
        }
        if let Some(keepalive) = keepalive
            && binding.asset_keepalive.is_none()
        {
            binding.asset_keepalive = Some(keepalive);
        }
        binding.resolve_error = Some(reason);
        if permanent {
            binding.resolve_failed = true;
            self.pending_asset_queue
                .retain(|(queued, queued_name)| !(*queued == handle && queued_name == name));
        }
    }

    /// Whether replaced asset textures are waiting to be destroyed in `ComputeRelease`.
    pub fn has_retired_textures(&self) -> bool {
        !self.retired_textures.is_empty()
    }

    /// Destroy all retired uploaded asset textures in `textures`.
    pub fn drain_retired_textures(&mut self, textures: &mut TextureStore) {
        for id in self.retired_textures.drain(..) {
            let _ = textures.destroy(id);
        }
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
