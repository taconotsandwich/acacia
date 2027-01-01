mod bindings;
pub mod dispatch;
mod package;
mod reload;

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, TextureRef};
use acacia_ecs::Resource;
use thiserror::Error;

use acacia_rhi::{Handle, TextureFormat as RhiTextureFormat};

use crate::bind_group_store::BindGroupStore;
use crate::buffer_store::BufferStore;
use crate::compute_buffer::ComputeBufferHandle;
use crate::compute_handle::{ComputeInput, ComputeKernel};
use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use crate::error::GpuError;
use crate::handle::{GpuBindGroupLayoutId, GpuBufferId, GpuComputePipelineId, GpuShaderModuleId, GpuTextureId};
use crate::pipeline_cache::PipelineCache;
use crate::runtime_render_texture::RuntimeRenderTextureEntry;
use crate::shader_module_store::ShaderModuleStore;
use crate::slot_map::SlotMap;
use crate::texture_format::TextureFormat;
use crate::texture_store::TextureStore;

pub use bindings::{ComputeInputError, ComputeQueueError, ComputeTextureBinding};
use bindings::{check_set_storage_texture, check_set_texture, dispatch_error_key};
pub use package::{
    ComputeKernelDescriptor, ComputeShaderMetadata, ComputeShaderPackage, ComputeShaderPackageError,
    ComputeStorageBufferLayout, ComputeStorageTextureLayout, ComputeTextureLayout, ComputeUniformField,
    ComputeUniformLayout,
};
pub use reload::ComputeShaderStores;

/// Data for a loaded compute shader.
pub struct ComputeShaderEntry {
    pub package: ComputeShaderPackage,
    pub module: Option<GpuShaderModuleId>,
    /// The shader asset the package is from, if it is from one.
    pub source: Option<AssetId>,
    pub kernels: Vec<ComputeKernelEntry>,
    /// The name each [`ComputeKernel`] slot stands for, in the order the
    /// shader's packages brought them. A reload only adds names.
    kernel_names: Vec<String>,
    /// The name each [`ComputeInput`] slot stands for, kept the same way.
    input_names: Vec<String>,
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

impl ComputeShaderEntry {
    fn new(package: ComputeShaderPackage, source: Option<AssetId>, module: Option<GpuShaderModuleId>) -> Self {
        let metadata = package.metadata();
        let kernels = metadata
            .kernels()
            .iter()
            .map(|kernel| ComputeKernelEntry {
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

        let mut entry = Self {
            package,
            source,
            module,
            kernel_names: Vec::new(),
            input_names: Vec::new(),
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
        entry.name_slots();
        entry
    }

    /// Give every kernel and input of the package that has no slot one.
    fn name_slots(&mut self) {
        let metadata = self.package.metadata();
        for kernel in metadata.kernels() {
            add_name(&mut self.kernel_names, &kernel.name);
        }
        let fields = metadata.uniforms().iter().map(|field| &field.name);
        let buffers = metadata.storage_buffers().iter().map(|layout| &layout.name);
        let textures = metadata.textures().iter().map(|layout| &layout.name);
        let storage_textures = metadata.storage_textures().iter().map(|layout| &layout.name);
        for name in fields.chain(buffers).chain(textures).chain(storage_textures) {
            add_name(&mut self.input_names, name);
        }
    }

    /// Whether the package has an input named `name`.
    fn has_input(&self, name: &str) -> bool {
        self.uniforms.contains_key(name)
            || self.storage_buffer_layouts.iter().any(|layout| layout.name == name)
            || self.texture_layouts.iter().any(|layout| layout.name == name)
            || self.storage_texture_layouts.iter().any(|layout| layout.name == name)
    }

    /// Write `bytes` at the start of uniform field `name`, which must hold at
    /// least that many bytes inside the uniform data. `expected` says what
    /// kind of input takes them.
    fn write_uniform(&mut self, name: String, bytes: &[u8], expected: &'static str) -> Result<(), ComputeInputError> {
        let field = self
            .uniforms
            .get(&name)
            .filter(|&&(offset, size)| size >= bytes.len() && offset + bytes.len() <= self.uniform_data.len());
        let Some(&(offset, _)) = field else {
            return Err(ComputeInputError::InputTypeMismatch { name, expected });
        };
        self.uniform_data[offset..offset + bytes.len()].copy_from_slice(bytes);
        self.uniform_dirty = true;
        Ok(())
    }

    /// Destroy what the entry owns on the GPU, apart from resolved textures,
    /// in each store given.
    fn free_gpu_objects(
        &self,
        shader_modules: Option<&mut ShaderModuleStore>,
        bind_groups: Option<&mut BindGroupStore>,
        buffers: Option<&mut BufferStore>,
        pipelines: Option<&mut PipelineCache>,
    ) {
        if let Some(module) = self.module {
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
            && let Some(buffer) = self.uniform_buffer
        {
            let _ = buffer_store.destroy(buffer);
        }
        if let Some(bind_group_store) = bind_groups {
            for kernel in &self.kernels {
                if let Some(layout) = kernel.bind_group_layout {
                    let _ = bind_group_store.destroy_layout(layout);
                }
            }
        }
    }
}

fn add_name(names: &mut Vec<String>, name: &str) {
    if slot_of(names, name).is_none() {
        names.push(name.to_string());
    }
}

/// The slot of `name` among `names`.
fn slot_of(names: &[String], name: &str) -> Option<u32> {
    let slot = names.iter().position(|known| known == name)?;
    u32::try_from(slot).ok()
}

pub type ComputeShaderHandle = Handle<ComputeShaderEntry>;

/// A kernel of the loaded package with its GPU objects.
pub struct ComputeKernelEntry {
    pub name: String,
    pub workgroup_size: [u32; 3],
    pub bindings: Vec<u32>,
    /// Bind group layout created lazily from parsed shader bindings.
    pub bind_group_layout: Option<GpuBindGroupLayoutId>,
    /// Pipeline handle created lazily on first dispatch.
    pub pipeline: Option<GpuComputePipelineId>,
}

#[derive(Debug, Error)]
pub enum ComputeDispatchError {
    /// What [`ComputeShaderRegistry::check_kernel`] and the other checks
    /// before a dispatch refuse, found when the dispatch runs.
    #[error(transparent)]
    Queue(#[from] ComputeQueueError),

    #[error("compute shader has no GPU shader module")]
    MissingShaderModule,

    #[error("invalid compute buffer handle for binding '{name}'")]
    InvalidBufferHandle { name: String },

    #[error("invalid texture handle for binding '{name}'")]
    InvalidTextureHandle { name: String },

    #[error("texture asset binding '{name}' is unresolved: {reason}")]
    TextureAssetUnresolved { name: String, reason: String },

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

    #[error("GPU error during compute dispatch: {0}")]
    Gpu(#[from] GpuError),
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
        self.shaders.insert(ComputeShaderEntry::new(package, None, module))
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

    /// The kernel whose entry point is `name`.
    pub fn kernel(&self, handle: ComputeShaderHandle, name: &str) -> Result<ComputeKernel, ComputeQueueError> {
        let entry = self.get(handle).ok_or(ComputeQueueError::InvalidShaderHandle)?;
        entry
            .kernels
            .iter()
            .any(|kernel| kernel.name == name)
            .then(|| slot_of(&entry.kernel_names, name))
            .flatten()
            .map(|slot| ComputeKernel {
                shader: handle.value(),
                slot,
            })
            .ok_or_else(|| ComputeQueueError::KernelNotFound { name: name.to_string() })
    }

    /// The input named `name` that a kernel of the shader uses.
    pub fn input(&self, handle: ComputeShaderHandle, name: &str) -> Result<ComputeInput, ComputeInputError> {
        let entry = self.get(handle).ok_or(ComputeInputError::InvalidShaderHandle)?;
        entry
            .has_input(name)
            .then(|| slot_of(&entry.input_names, name))
            .flatten()
            .map(|slot| ComputeInput {
                shader: handle.value(),
                slot,
            })
            .ok_or_else(|| ComputeInputError::InputNotFound { name: name.to_string() })
    }

    /// The name `input` stands for in the shader it is from, while that lives.
    pub fn input_name(&self, input: ComputeInput) -> Option<&str> {
        let handle = ComputeShaderHandle::from_bits(input.shader)?;
        let names = &self.get(handle)?.input_names;
        names.get(input.slot as usize).map(String::as_str)
    }

    /// Where `kernel` is among the kernels shader `handle` has loaded.
    fn kernel_index(&self, handle: ComputeShaderHandle, kernel: ComputeKernel) -> Result<usize, ComputeQueueError> {
        let entry = self.get(handle).ok_or(ComputeQueueError::InvalidShaderHandle)?;
        if kernel.shader != handle.value() {
            return Err(ComputeQueueError::ForeignKernel);
        }
        let name = entry
            .kernel_names
            .get(kernel.slot as usize)
            .ok_or(ComputeQueueError::ForeignKernel)?;
        entry
            .kernels
            .iter()
            .position(|loaded| loaded.name == *name)
            .ok_or_else(|| ComputeQueueError::KernelNotFound { name: name.clone() })
    }

    /// What shader `handle` has loaded for `kernel`.
    pub(crate) fn kernel_entry(
        &self,
        handle: ComputeShaderHandle,
        kernel: ComputeKernel,
    ) -> Result<&ComputeKernelEntry, ComputeQueueError> {
        let index = self.kernel_index(handle, kernel)?;
        self.get(handle)
            .and_then(|entry| entry.kernels.get(index))
            .ok_or(ComputeQueueError::InvalidShaderHandle)
    }

    /// What shader `handle` has loaded for `kernel`, to change.
    pub(crate) fn kernel_entry_mut(
        &mut self,
        handle: ComputeShaderHandle,
        kernel: ComputeKernel,
    ) -> Result<&mut ComputeKernelEntry, ComputeQueueError> {
        let index = self.kernel_index(handle, kernel)?;
        self.get_mut(handle)
            .and_then(|entry| entry.kernels.get_mut(index))
            .ok_or(ComputeQueueError::InvalidShaderHandle)
    }

    /// Shader `handle` with the name of its `input`, which the loaded package
    /// must still have.
    fn entry_with_input(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
    ) -> Result<(&mut ComputeShaderEntry, String), ComputeInputError> {
        let entry = self
            .shaders
            .get_mut(handle)
            .map_err(|_| ComputeInputError::InvalidShaderHandle)?;
        if input.shader != handle.value() {
            return Err(ComputeInputError::ForeignInput);
        }
        let name = entry
            .input_names
            .get(input.slot as usize)
            .ok_or(ComputeInputError::ForeignInput)?
            .clone();
        if !entry.has_input(&name) {
            return Err(ComputeInputError::InputNotFound { name });
        }
        Ok((entry, name))
    }

    /// Set the scalar float `input`, which must be finite.
    pub fn set_float(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
        value: f32,
    ) -> Result<(), ComputeInputError> {
        let (entry, name) = self.entry_with_input(handle, input)?;
        if !value.is_finite() {
            return Err(ComputeInputError::NonFiniteValue { name });
        }
        entry.write_uniform(name, &value.to_le_bytes(), "a number in the uniform block")
    }

    /// Set the scalar int `input`.
    pub fn set_int(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
        value: i32,
    ) -> Result<(), ComputeInputError> {
        let (entry, name) = self.entry_with_input(handle, input)?;
        entry.write_uniform(name, &value.to_le_bytes(), "a number in the uniform block")
    }

    /// Set the vec4 `input`, whose components must be finite.
    pub fn set_vector(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
        value: [f32; 4],
    ) -> Result<(), ComputeInputError> {
        let (entry, name) = self.entry_with_input(handle, input)?;
        if !value.iter().all(|component| component.is_finite()) {
            return Err(ComputeInputError::NonFiniteValue { name });
        }
        let mut bytes = [0u8; 16];
        for (chunk, component) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(value) {
            chunk.copy_from_slice(&component.to_le_bytes());
        }
        entry.write_uniform(name, &bytes, "a vec4 in the uniform block")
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
        self.destroy_with_optional_gpu_resources(handle, Some(shader_modules), None, None, None, pipelines)
    }

    /// Destroy a compute shader and what its entry owns in each store given.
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
        entry.free_gpu_objects(shader_modules, bind_groups, buffers, pipelines);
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

    /// Bind `buffer` to the storage buffer `input` for the dispatches that
    /// follow. `None` stands for a buffer that is gone, and is refused.
    pub fn set_buffer_binding(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
        buffer: Option<ComputeBufferHandle>,
    ) -> Result<(), ComputeInputError> {
        let (entry, name) = self.entry_with_input(handle, input)?;
        if !entry.storage_buffer_layouts.iter().any(|layout| layout.name == name) {
            return Err(ComputeInputError::InputTypeMismatch {
                name,
                expected: "a storage buffer",
            });
        }
        let Some(buffer) = buffer else {
            return Err(ComputeInputError::InvalidBuffer { name });
        };
        entry.buffer_bindings.insert(name, buffer.value());
        Ok(())
    }

    /// Validate and bind `texture` to the sampled texture `input`.
    /// Leaves any previous binding intact when refused.
    pub fn set_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
        texture: TextureRef,
    ) -> Result<(), ComputeInputError> {
        let (entry, name) = self.entry_with_input(handle, input)?;
        check_set_texture(entry, &name, texture)?;
        self.apply_set_texture(handle, &name, texture);
        Ok(())
    }

    /// Apply a texture binding that passed [`check_set_texture`].
    fn apply_set_texture(&mut self, handle: ComputeShaderHandle, name: &str, texture: TextureRef) {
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

    /// Validate and bind `render_texture`, with its format and sample count,
    /// to the write-only storage texture `input`. `None` stands for a render
    /// texture that is gone, and is refused. Leaves any previous binding
    /// intact when refused.
    pub fn set_storage_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        input: ComputeInput,
        render_texture: Option<(Handle<RuntimeRenderTextureEntry>, TextureFormat, u32)>,
    ) -> Result<(), ComputeInputError> {
        let (entry, name) = self.entry_with_input(handle, input)?;
        let Some((render_texture, format, sample_count)) = render_texture else {
            return Err(ComputeInputError::InvalidRenderTexture { name });
        };
        check_set_storage_texture(entry, &name, format, sample_count)?;
        entry.storage_texture_bindings.insert(name, render_texture.value());
        Ok(())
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

    /// Checks that `handle` is a live shader that has `kernel` and that every
    /// input the kernel uses has been set, as every dispatch must be before it
    /// is queued.
    pub fn check_kernel(&self, handle: ComputeShaderHandle, kernel: ComputeKernel) -> Result<(), ComputeQueueError> {
        let kernel = self.kernel_entry(handle, kernel)?;
        let entry = self.get(handle).ok_or(ComputeQueueError::InvalidShaderHandle)?;
        let active_bindings = &kernel.bindings;
        for layout in &entry.storage_buffer_layouts {
            if active_bindings.contains(&layout.binding) && !entry.buffer_bindings.contains_key(&layout.name) {
                return Err(ComputeQueueError::InputNotSet {
                    name: layout.name.clone(),
                });
            }
        }
        for layout in &entry.texture_layouts {
            if active_bindings.contains(&layout.binding) && !entry.texture_bindings.contains_key(&layout.name) {
                return Err(ComputeQueueError::InputNotSet {
                    name: layout.name.clone(),
                });
            }
        }
        for layout in &entry.storage_texture_layouts {
            if active_bindings.contains(&layout.binding) && !entry.storage_texture_bindings.contains_key(&layout.name) {
                return Err(ComputeQueueError::InputNotSet {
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

#[cfg(test)]
#[path = "tests/compute_shader/mod.rs"]
mod tests;
