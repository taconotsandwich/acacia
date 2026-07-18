use std::collections::{HashMap, HashSet};

use acacia_ecs::Resource;
use thiserror::Error;

use crate::bind_group_store::{BindGroupEntry, BindGroupStore};
use crate::buffer_store::BufferStore;
use crate::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{BindGroupLayoutHandle, BufferHandle, Handle, TextureHandle};
use crate::pipeline_cache::PipelineCache;
use crate::runtime_texture::{RuntimeTexture, Tex2DRegistry};
use crate::shader_module_store::ShaderModuleStore;
use crate::slot_map::SlotMap;
use crate::{ComputePipelineDescriptor, SamplerCache, TextureStore};

/// Data for a loaded compute shader.
pub struct ComputeShaderEntry {
    pub source: String,
    pub module: Option<crate::ShaderModuleHandle>,
    pub kernels: Vec<ComputeKernel>,
    /// Uniform buffer: name -> (offset, size) for scalar parameters.
    pub uniforms: HashMap<String, (usize, usize)>,
    /// CPU-side uniform data, flushed to GPU before dispatch.
    pub uniform_data: Vec<u8>,
    /// Buffer bindings: name -> buffer handle bits (set via FFI, consumed by render system).
    pub buffer_bindings: HashMap<String, u64>,
    /// Texture bindings: name -> texture handle bits (set via FFI, consumed by render system).
    pub texture_bindings: HashMap<String, u64>,
    /// Parsed group-0 storage buffer binding declarations.
    pub storage_buffer_layouts: Vec<ComputeStorageBufferLayout>,
    /// Parsed group-0 uniform buffer binding declarations.
    pub uniform_layouts: Vec<ComputeUniformLayout>,
    /// Parsed group-0 sampled texture binding declarations.
    pub texture_layouts: Vec<ComputeTextureLayout>,
    /// Bindings that are valid WGSL but not supported by the current executor.
    pub unsupported_bindings: Vec<ComputeUnsupportedBinding>,
    /// True when the CPU uniform data must be uploaded before dispatch.
    pub uniform_dirty: bool,
    /// GPU-side uniform buffer, created lazily when a dispatch needs it.
    pub uniform_buffer: Option<BufferHandle>,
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
    pub sample_type: ComputeTextureSampleType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComputeTextureSampleType {
    Float,
    Uint,
    Sint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeUnsupportedBinding {
    pub name: String,
    pub binding: Option<u32>,
    pub reason: String,
}

pub struct ComputeKernel {
    pub name: String,
    pub workgroup_size: [u32; 3],
    /// Bind group layout created lazily from parsed shader bindings.
    pub bind_group_layout: Option<BindGroupLayoutHandle>,
    /// Pipeline handle created lazily on first dispatch.
    pub pipeline: Option<crate::ComputePipelineHandle>,
}

#[derive(Debug, Error)]
pub enum ComputeDispatchError {
    #[error("invalid compute shader handle")]
    InvalidShaderHandle,

    #[error("compute shader has no GPU shader module")]
    MissingShaderModule,

    #[error("invalid compute kernel index")]
    InvalidKernelIndex,

    #[error("missing compute buffer binding '{name}'")]
    MissingBufferBinding { name: String },

    #[error("missing texture binding '{name}'")]
    MissingTextureBinding { name: String },

    #[error("invalid compute buffer handle for binding '{name}'")]
    InvalidBufferHandle { name: String },

    #[error("invalid runtime texture handle for binding '{name}'")]
    InvalidTextureHandle { name: String },

    #[error("uniform binding '{name}' has no parsed uniform data")]
    EmptyUniformData { name: String },

    #[error("duplicate compute binding index {binding}")]
    DuplicateBinding { binding: u32 },

    #[error("unsupported compute binding '{name}': {reason}")]
    UnsupportedBinding { name: String, reason: String },

    #[error("GPU error during compute dispatch: {0}")]
    Gpu(#[from] GpuError),
}

/// Registry for compute shaders, backed by a generational slot map.
pub struct ComputeShaderRegistry {
    shaders: SlotMap<ComputeShaderEntry>,
}

impl Resource for ComputeShaderRegistry {}

impl ComputeShaderRegistry {
    pub fn new() -> Self {
        Self {
            shaders: SlotMap::new("compute_shader"),
        }
    }

    /// Load a compute shader from WGSL source string. Returns handle.
    ///
    /// This headless path stores source without creating a GPU module. Use
    /// [`Self::load_with_module`] when a GPU device is available.
    pub fn load(&mut self, source: String) -> ComputeShaderHandle {
        self.insert_entry(source, None)
    }

    /// Load preprocessed compute shader source without a GPU module.
    pub fn load_preprocessed(&mut self, source: String) -> Result<ComputeShaderHandle, GpuError> {
        Ok(self.insert_entry(source, None))
    }

    /// Load a compute shader and create a real `wgpu::ShaderModule`.
    pub fn load_with_module(
        &mut self,
        source: String,
        gpu: &GpuDevice,
        shader_modules: &mut ShaderModuleStore,
    ) -> Result<ComputeShaderHandle, GpuError> {
        let module = shader_modules.create(gpu, "compute_shader", &source)?;
        Ok(self.insert_entry(source, Some(module)))
    }

    fn insert_entry(
        &mut self,
        source: String,
        module: Option<crate::ShaderModuleHandle>,
    ) -> ComputeShaderHandle {
        let kernels = parse_kernels(&source);
        let uniforms = parse_uniforms(&source);
        let storage_buffer_layouts = parse_storage_buffer_layouts(&source);
        let uniform_layouts = parse_uniform_layouts(&source);
        let texture_layouts = parse_texture_layouts(&source);
        let unsupported_bindings = parse_unsupported_bindings(&source);
        let uniform_size = uniforms
            .values()
            .map(|&(off, sz)| off + sz)
            .max()
            .unwrap_or(0);

        let entry = ComputeShaderEntry {
            source,
            module,
            kernels,
            uniforms,
            uniform_data: vec![0u8; uniform_size],
            buffer_bindings: HashMap::new(),
            texture_bindings: HashMap::new(),
            storage_buffer_layouts,
            uniform_layouts,
            texture_layouts,
            unsupported_bindings,
            uniform_dirty: uniform_size > 0,
            uniform_buffer: None,
        };
        self.shaders.insert(entry)
    }

    /// Find a kernel index by entry point name.
    pub fn find_kernel(&self, handle: ComputeShaderHandle, name: &str) -> Option<usize> {
        let entry = self.shaders.get(handle).ok()?;
        entry.kernels.iter().position(|k| k.name == name)
    }

    /// Set a scalar float parameter by name.
    pub fn set_float(&mut self, handle: ComputeShaderHandle, name: &str, value: f32) -> bool {
        let entry = match self.shaders.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        if let Some(&(offset, size)) = entry.uniforms.get(name) {
            if size >= 4 && offset + 4 <= entry.uniform_data.len() {
                entry.uniform_data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                entry.uniform_dirty = true;
                return true;
            }
        }
        false
    }

    /// Set a scalar int parameter by name.
    pub fn set_int(&mut self, handle: ComputeShaderHandle, name: &str, value: i32) -> bool {
        let entry = match self.shaders.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        if let Some(&(offset, size)) = entry.uniforms.get(name) {
            if size >= 4 && offset + 4 <= entry.uniform_data.len() {
                entry.uniform_data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                entry.uniform_dirty = true;
                return true;
            }
        }
        false
    }

    /// Set a vec4 parameter by name.
    pub fn set_vector(&mut self, handle: ComputeShaderHandle, name: &str, value: [f32; 4]) -> bool {
        let entry = match self.shaders.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        if let Some(&(offset, size)) = entry.uniforms.get(name) {
            if size >= 16 && offset + 16 <= entry.uniform_data.len() {
                for (i, &v) in value.iter().enumerate() {
                    let start = offset + i * 4;
                    entry.uniform_data[start..start + 4].copy_from_slice(&v.to_le_bytes());
                }
                entry.uniform_dirty = true;
                return true;
            }
        }
        false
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
        if let Some(buffer_store) = buffers {
            if let Some(buffer) = entry.uniform_buffer {
                let _ = buffer_store.destroy(buffer);
            }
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
    pub fn set_buffer_binding(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        buffer_handle_bits: u64,
    ) -> bool {
        let entry = match self.shaders.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        entry
            .buffer_bindings
            .insert(name.to_string(), buffer_handle_bits);
        true
    }

    /// Bind a texture to a shader by name (recorded for later GPU dispatch).
    /// Returns `true` on success, `false` for invalid handle.
    pub fn set_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        texture_handle_bits: u64,
    ) -> bool {
        let Ok(entry) = self.shaders.get_mut(handle) else {
            return false;
        };
        if entry
            .unsupported_bindings
            .iter()
            .any(|binding| binding.name == name)
            || !entry
                .texture_layouts
                .iter()
                .any(|layout| layout.name == name)
        {
            return false;
        }
        entry
            .texture_bindings
            .insert(name.to_string(), texture_handle_bits);
        true
    }

    /// Record a texture binding even when the current dispatch executor cannot
    /// consume it. Intended for future texture dispatch support.
    pub fn record_texture_binding(
        &mut self,
        handle: ComputeShaderHandle,
        name: &str,
        texture_handle_bits: u64,
    ) -> bool {
        let entry = match self.shaders.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        entry
            .texture_bindings
            .insert(name.to_string(), texture_handle_bits);
        true
    }

    /// Returns the number of kernels for a shader, or 0 for invalid handles.
    pub fn kernel_count(&self, handle: ComputeShaderHandle) -> usize {
        self.shaders
            .get(handle)
            .map(|e| e.kernels.len())
            .unwrap_or(0)
    }
}

impl Default for ComputeShaderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

include!("compute_shader/parsing.rs");
include!("compute_shader/dispatch.rs");

#[cfg(test)]
#[path = "compute_shader/tests.rs"]
mod tests;
