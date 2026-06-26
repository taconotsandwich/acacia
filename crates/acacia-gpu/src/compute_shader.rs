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

/// Parse `@compute @workgroup_size(X, Y, Z) fn name(...)` from WGSL source.
/// This is a simple regex-free parser. It looks for lines with `@compute` and
/// extracts the workgroup size and function name.
fn parse_kernels(source: &str) -> Vec<ComputeKernel> {
    let mut kernels = Vec::new();
    let mut chars = source.char_indices().peekable();

    while let Some((i, _)) = chars.peek() {
        let remaining = &source[*i..];

        if remaining.starts_with("@compute") {
            // Find @workgroup_size(x, y, z)
            let wg_size = if let Some(wg_start) = remaining.find("@workgroup_size(") {
                let args_start = wg_start + "@workgroup_size(".len();
                if let Some(paren_end) = remaining[args_start..].find(')') {
                    let args = &remaining[args_start..args_start + paren_end];
                    parse_workgroup_size(args)
                } else {
                    [1, 1, 1]
                }
            } else {
                [1, 1, 1]
            };

            // Find "fn name("
            if let Some(fn_pos) = remaining.find("fn ") {
                let name_start = fn_pos + 3;
                let name_end = remaining[name_start..]
                    .find('(')
                    .map(|p| name_start + p)
                    .unwrap_or(name_start);
                let name = remaining[name_start..name_end].trim().to_string();
                if !name.is_empty() {
                    kernels.push(ComputeKernel {
                        name,
                        workgroup_size: wg_size,
                        bind_group_layout: None,
                        pipeline: None,
                    });
                }
            }

            // Skip past this @compute block
            let skip = remaining.find("fn ").unwrap_or(8) + 3;
            for _ in 0..skip {
                chars.next();
            }
        } else {
            chars.next();
        }
    }

    kernels
}

fn parse_storage_buffer_layouts(source: &str) -> Vec<ComputeStorageBufferLayout> {
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("var<storage") {
                return None;
            }
            let group = extract_attribute_u32(statement, "@group(")?;
            if group != 0 {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(")?;
            let name = extract_var_name(statement)?;
            let read_only = storage_binding_is_read_only(statement);
            Some(ComputeStorageBufferLayout {
                name,
                binding,
                read_only,
            })
        })
        .collect()
}

fn parse_uniform_layouts(source: &str) -> Vec<ComputeUniformLayout> {
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("var<uniform>") {
                return None;
            }
            let group = extract_attribute_u32(statement, "@group(")?;
            if group != 0 {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(")?;
            let name = extract_var_name(statement)?;
            Some(ComputeUniformLayout { name, binding })
        })
        .collect()
}

fn parse_texture_layouts(source: &str) -> Vec<ComputeTextureLayout> {
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("texture_2d<") || statement.contains("texture_storage_") {
                return None;
            }
            let group = extract_attribute_u32(statement, "@group(")?;
            if group != 0 {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(")?;
            let name = extract_plain_var_name(statement)?;
            let sample_type = parse_texture_sample_type(statement)?;
            Some(ComputeTextureLayout {
                name,
                binding,
                sample_type,
            })
        })
        .collect()
}

fn parse_texture_sample_type(statement: &str) -> Option<ComputeTextureSampleType> {
    if statement.contains("texture_2d<f32>") {
        Some(ComputeTextureSampleType::Float)
    } else {
        None
    }
}

fn parse_unsupported_bindings(source: &str) -> Vec<ComputeUnsupportedBinding> {
    let storage = parse_storage_buffer_layouts(source);
    let uniforms = parse_uniform_layouts(source);
    let textures = parse_texture_layouts(source);
    source
        .split(';')
        .filter_map(|statement| {
            let without_comments = strip_line_comments(statement);
            let statement = without_comments.trim();
            if !statement.contains("@binding(") || !statement.contains("var") {
                return None;
            }
            let binding = extract_attribute_u32(statement, "@binding(");
            let name = extract_var_name(statement).or_else(|| extract_plain_var_name(statement))?;
            if storage.iter().any(|layout| layout.name == name)
                || uniforms.iter().any(|layout| layout.name == name)
                || textures.iter().any(|layout| layout.name == name)
            {
                return None;
            }
            let reason = if let Some(group) = extract_attribute_u32(statement, "@group(") {
                if group != 0 {
                    format!("only @group(0) compute bindings are supported, found @group({group})")
                } else if statement.contains("texture_2d<u32>")
                    || statement.contains("texture_2d<i32>")
                {
                    "integer sampled runtime texture formats are not implemented".to_string()
                } else if statement.contains("texture_") || statement.contains("sampler") {
                    "texture and sampler compute bindings are not implemented".to_string()
                } else {
                    "binding declaration is not supported by the compute dispatch executor"
                        .to_string()
                }
            } else {
                "compute bindings must declare @group(0)".to_string()
            };
            Some(ComputeUnsupportedBinding {
                name,
                binding,
                reason,
            })
        })
        .collect()
}

fn strip_line_comments(statement: &str) -> String {
    statement
        .lines()
        .map(|line| line.split_once("//").map_or(line, |(before, _)| before))
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_attribute_u32(statement: &str, attribute: &str) -> Option<u32> {
    let start = statement.find(attribute)? + attribute.len();
    let end = statement[start..].find(')')? + start;
    statement[start..end].trim().parse().ok()
}

fn extract_var_name(statement: &str) -> Option<String> {
    let var_pos = statement.find("var<")?;
    let after_var = &statement[var_pos..];
    let close = after_var.find('>')?;
    let after_close = after_var[close + 1..].trim_start();
    let colon = after_close.find(':')?;
    let name = after_close[..colon].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn extract_plain_var_name(statement: &str) -> Option<String> {
    let var_pos = statement.find("var ")?;
    let after_var = statement[var_pos + 4..].trim_start();
    let colon = after_var.find(':')?;
    let name = after_var[..colon].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn storage_binding_is_read_only(statement: &str) -> bool {
    let Some(var_pos) = statement.find("var<storage") else {
        return true;
    };
    let after_var = &statement[var_pos..];
    let Some(close) = after_var.find('>') else {
        return true;
    };
    !after_var[..close].contains("read_write")
}

fn binding_used_by_kernel(
    source: &str,
    kernel_name: &str,
    binding_name: &str,
    kernel_count: usize,
) -> bool {
    if kernel_count <= 1 {
        return true;
    }
    let mut visited = HashSet::new();
    function_uses_identifier(source, kernel_name, binding_name, &mut visited).unwrap_or(true)
}

fn function_uses_identifier(
    source: &str,
    function_name: &str,
    ident: &str,
    visited: &mut HashSet<String>,
) -> Option<bool> {
    if !visited.insert(function_name.to_string()) {
        return Some(false);
    }
    let body = extract_function_body(source, function_name)?;
    if contains_identifier(body, ident) {
        return Some(true);
    }
    for callee in parse_function_names(source) {
        if callee == function_name || !contains_identifier(body, &callee) {
            continue;
        }
        if function_uses_identifier(source, &callee, ident, visited).unwrap_or(true) {
            return Some(true);
        }
    }
    Some(false)
}

fn parse_function_names(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut search_start = 0;
    while let Some(fn_rel) = source[search_start..].find("fn ") {
        let fn_pos = search_start + fn_rel;
        let name_start = fn_pos + 3;
        let Some(name_end_rel) = source[name_start..].find('(') else {
            break;
        };
        let name_end = name_start + name_end_rel;
        let name = source[name_start..name_end].trim();
        if !name.is_empty() {
            names.push(name.to_string());
        }
        search_start = name_end;
    }
    names
}

fn extract_function_body<'a>(source: &'a str, function_name: &str) -> Option<&'a str> {
    let mut search_start = 0;
    while let Some(fn_rel) = source[search_start..].find("fn ") {
        let fn_pos = search_start + fn_rel;
        let name_start = fn_pos + 3;
        let name_end = source[name_start..].find('(')? + name_start;
        if source[name_start..name_end].trim() != function_name {
            search_start = name_end;
            continue;
        }
        let body_start = source[name_end..].find('{')? + name_end;
        let mut depth = 0usize;
        for (offset, ch) in source[body_start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        let start = body_start + 1;
                        let end = body_start + offset;
                        return Some(&source[start..end]);
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    None
}

fn contains_identifier(source: &str, ident: &str) -> bool {
    source
        .split(|ch: char| !(ch == '_' || ch.is_ascii_alphanumeric()))
        .any(|part| part == ident)
}

fn parse_workgroup_size(args: &str) -> [u32; 3] {
    let parts: Vec<u32> = args
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    [
        parts.first().copied().unwrap_or(1),
        parts.get(1).copied().unwrap_or(1),
        parts.get(2).copied().unwrap_or(1),
    ]
}

/// Parse uniform struct fields from WGSL source. This is a simplified parser
/// that looks for `var<uniform>` blocks and extracts field names with offset
/// estimates based on type sizes.
fn parse_uniforms(source: &str) -> HashMap<String, (usize, usize)> {
    let mut uniforms = HashMap::new();

    // Find struct used with var<uniform>
    // Look for: struct StructName { field: type, ... }
    // Then: var<uniform> name: StructName
    // For simplicity, we parse all struct definitions and map fields.

    let mut offset = 0usize;
    for line in source.lines() {
        let trimmed = line.trim();

        // Look for field definitions like "name: type,"
        if trimmed.contains(':') && !trimmed.starts_with("//") && !trimmed.starts_with('@') {
            // Could be a struct field
            if let Some(colon_pos) = trimmed.find(':') {
                let field_name = trimmed[..colon_pos].trim();
                let type_part = trimmed[colon_pos + 1..].trim().trim_end_matches(',');

                // Skip if it looks like a variable declaration (has var, let, etc.)
                if field_name.starts_with("var")
                    || field_name.starts_with("let")
                    || field_name.starts_with("fn")
                    || field_name.contains(' ')
                    || field_name.contains('<')
                    || field_name.contains('@')
                    || field_name.starts_with('{')
                    || field_name.starts_with('}')
                {
                    continue;
                }

                let size = type_size(type_part);
                if size > 0 && !field_name.starts_with('_') {
                    uniforms.insert(field_name.to_string(), (offset, size));
                    offset += size;
                    // Align to 4 bytes
                    offset = (offset + 3) & !3;
                }
            }
        }
    }

    uniforms
}

/// Estimate the byte size of a WGSL type.
fn type_size(ty: &str) -> usize {
    let ty = ty.trim();
    match ty {
        "f32" | "i32" | "u32" => 4,
        "vec2f" | "vec2<f32>" | "vec2i" | "vec2<i32>" | "vec2u" | "vec2<u32>" => 8,
        "vec3f" | "vec3<f32>" | "vec3i" | "vec3<i32>" | "vec3u" | "vec3<u32>" => 12,
        "vec4f" | "vec4<f32>" | "vec4i" | "vec4<i32>" | "vec4u" | "vec4<u32>" => 16,
        "mat4x4f" | "mat4x4<f32>" => 64,
        "mat3x3f" | "mat3x3<f32>" => 48,
        _ => 0,
    }
}

/// A pending compute dispatch recorded by FFI, consumed by the render system.
#[derive(Debug, Clone)]
pub struct PendingDispatch {
    pub shader_handle: ComputeShaderHandle,
    pub kernel_index: usize,
    pub groups: [u32; 3],
}

/// Queue of deferred compute dispatches recorded by FFI calls.
pub struct ComputeDispatchQueue {
    pending: Vec<PendingDispatch>,
}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.extend(source.drain(..));
    drained
}

impl Resource for ComputeDispatchQueue {}

impl ComputeDispatchQueue {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
        }
    }

    pub fn push(&mut self, dispatch: PendingDispatch) {
        self.pending.push(dispatch);
    }

    pub fn drain(&mut self) -> Vec<PendingDispatch> {
        drain_vec_preserving_capacity(&mut self.pending)
    }
}

impl Default for ComputeDispatchQueue {
    fn default() -> Self {
        Self::new()
    }
}

pub struct ComputeDispatchContext<'a> {
    pub gpu: &'a GpuDevice,
    pub shader_modules: &'a ShaderModuleStore,
    pub bind_groups: &'a mut BindGroupStore,
    pub buffer_store: &'a mut BufferStore,
    pub texture_store: &'a mut TextureStore,
    pub runtime_textures: &'a mut Tex2DRegistry,
    pub sampler_cache: &'a SamplerCache,
    pub pipeline_cache: &'a mut PipelineCache,
}

pub fn execute_compute_dispatches(
    queue: &mut ComputeDispatchQueue,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    context: &mut ComputeDispatchContext<'_>,
) -> Result<usize, ComputeDispatchError> {
    let pending = queue.drain();
    let mut executed = 0;

    for (index, dispatch) in pending.iter().enumerate() {
        if let Err(err) = execute_single_dispatch(dispatch, shaders, compute_buffers, context) {
            queue.pending.extend_from_slice(&pending[index + 1..]);
            return Err(err);
        }
        executed += 1;
    }

    Ok(executed)
}

fn execute_single_dispatch(
    dispatch: &PendingDispatch,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    context: &mut ComputeDispatchContext<'_>,
) -> Result<(), ComputeDispatchError> {
    let plan = build_dispatch_plan(
        dispatch,
        shaders,
        compute_buffers,
        context.gpu,
        context.buffer_store,
        context.texture_store,
        context.runtime_textures,
    )?;

    let layout_handle = if plan.has_bindings() {
        Some(match plan.bind_group_layout {
            Some(layout) => layout,
            None => {
                let layout =
                    create_compute_bind_group_layout(context.bind_groups, context.gpu, &plan)?;
                let entry = shaders
                    .get_mut(dispatch.shader_handle)
                    .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
                let kernel = entry
                    .kernels
                    .get_mut(dispatch.kernel_index)
                    .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
                kernel.bind_group_layout = Some(layout);
                layout
            }
        })
    } else {
        None
    };

    let pipeline = match plan.pipeline {
        Some(pipeline) => pipeline,
        None => {
            let layout = if let Some(layout_handle) = layout_handle {
                vec![layout_handle]
            } else {
                Vec::new()
            };
            let desc = ComputePipelineDescriptor {
                label: "compute_dispatch",
                layout: &layout,
                shader: plan.module,
                entry_point: &plan.kernel_name,
            };
            let pipeline = context.pipeline_cache.get_or_create_compute(
                context.gpu,
                context.shader_modules,
                context.bind_groups,
                &desc,
            )?;
            let entry = shaders
                .get_mut(dispatch.shader_handle)
                .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
            let kernel = entry
                .kernels
                .get_mut(dispatch.kernel_index)
                .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
            kernel.pipeline = Some(pipeline);
            pipeline
        }
    };

    let pipeline_ref = context.pipeline_cache.get_compute(pipeline)?;
    let bind_group = match layout_handle {
        Some(layout_handle) => Some(create_compute_bind_group(
            context.bind_groups,
            context.gpu,
            layout_handle,
            &plan,
            context.buffer_store,
            context.texture_store,
            context.sampler_cache,
        )?),
        None => None,
    };

    let result = (|| {
        let mut encoder =
            context
                .gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("compute_dispatch"),
                });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("compute_dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline_ref);
            if let Some(bind_group) = bind_group {
                let bind_group_ref = context.bind_groups.get_group(bind_group)?;
                pass.set_bind_group(0, bind_group_ref, &[]);
            }
            pass.dispatch_workgroups(dispatch.groups[0], dispatch.groups[1], dispatch.groups[2]);
        }
        context.gpu.submit(encoder.finish());
        Ok(())
    })();

    if let Some(bind_group) = bind_group {
        let _ = context.bind_groups.destroy_group(bind_group);
    }

    result
}

struct DispatchPlan {
    module: crate::ShaderModuleHandle,
    kernel_name: String,
    bind_group_layout: Option<BindGroupLayoutHandle>,
    pipeline: Option<crate::ComputePipelineHandle>,
    storage_buffers: Vec<ResolvedStorageBuffer>,
    uniform_buffers: Vec<ResolvedUniformBuffer>,
    textures: Vec<ResolvedTexture>,
}

impl DispatchPlan {
    fn has_bindings(&self) -> bool {
        !self.storage_buffers.is_empty()
            || !self.uniform_buffers.is_empty()
            || !self.textures.is_empty()
    }
}

struct ResolvedStorageBuffer {
    binding: u32,
    read_only: bool,
    buffer: BufferHandle,
}

struct ResolvedUniformBuffer {
    binding: u32,
    buffer: BufferHandle,
}

struct ResolvedTexture {
    binding: u32,
    sample_type: ComputeTextureSampleType,
    texture: TextureHandle,
}

fn build_dispatch_plan(
    dispatch: &PendingDispatch,
    shaders: &mut ComputeShaderRegistry,
    compute_buffers: &mut ComputeBufferRegistry,
    gpu: &GpuDevice,
    buffer_store: &mut BufferStore,
    texture_store: &mut TextureStore,
    runtime_textures: &mut Tex2DRegistry,
) -> Result<DispatchPlan, ComputeDispatchError> {
    let entry = shaders
        .get_mut(dispatch.shader_handle)
        .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
    let module = entry
        .module
        .ok_or(ComputeDispatchError::MissingShaderModule)?;
    let kernel = entry
        .kernels
        .get(dispatch.kernel_index)
        .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
    let kernel_name = kernel.name.clone();
    let bind_group_layout = kernel.bind_group_layout;
    let pipeline = kernel.pipeline;
    let kernel_count = entry.kernels.len();

    if let Some(binding) = entry.unsupported_bindings.iter().find(|binding| {
        binding_used_by_kernel(&entry.source, &kernel_name, &binding.name, kernel_count)
    }) {
        return Err(ComputeDispatchError::UnsupportedBinding {
            name: binding.name.clone(),
            reason: binding.reason.clone(),
        });
    }

    let active_storage_layouts = entry.storage_buffer_layouts.iter().filter(|layout| {
        binding_used_by_kernel(&entry.source, &kernel_name, &layout.name, kernel_count)
    });
    let mut storage_buffers = Vec::new();
    for layout in active_storage_layouts {
        let Some(bits) = entry.buffer_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingBufferBinding {
                name: layout.name.clone(),
            });
        };
        let handle: Handle<ComputeBufferEntry> = unsafe { Handle::from_bits(*bits) };
        let Some(buffer) = compute_buffers.ensure_gpu_buffer(handle, gpu, buffer_store) else {
            return Err(ComputeDispatchError::InvalidBufferHandle {
                name: layout.name.clone(),
            });
        };
        storage_buffers.push(ResolvedStorageBuffer {
            binding: layout.binding,
            read_only: layout.read_only,
            buffer,
        });
    }

    let uniform_buffer = ensure_uniform_buffer(entry, gpu, buffer_store)?;
    let uniform_buffers = entry
        .uniform_layouts
        .iter()
        .filter(|layout| {
            binding_used_by_kernel(&entry.source, &kernel_name, &layout.name, kernel_count)
        })
        .map(|layout| {
            let buffer = uniform_buffer.ok_or_else(|| ComputeDispatchError::EmptyUniformData {
                name: layout.name.clone(),
            })?;
            Ok(ResolvedUniformBuffer {
                binding: layout.binding,
                buffer,
            })
        })
        .collect::<Result<Vec<_>, ComputeDispatchError>>()?;

    let active_texture_layouts = entry.texture_layouts.iter().filter(|layout| {
        binding_used_by_kernel(&entry.source, &kernel_name, &layout.name, kernel_count)
    });
    let mut textures = Vec::new();
    for layout in active_texture_layouts {
        let Some(bits) = entry.texture_bindings.get(&layout.name) else {
            return Err(ComputeDispatchError::MissingTextureBinding {
                name: layout.name.clone(),
            });
        };
        let handle: Handle<RuntimeTexture> = unsafe { Handle::from_bits(*bits) };
        let Some(texture) = runtime_textures.ensure_gpu_texture(handle, gpu, texture_store) else {
            return Err(ComputeDispatchError::InvalidTextureHandle {
                name: layout.name.clone(),
            });
        };
        textures.push(ResolvedTexture {
            binding: layout.binding,
            sample_type: layout.sample_type,
            texture,
        });
    }

    Ok(DispatchPlan {
        module,
        kernel_name,
        bind_group_layout,
        pipeline,
        storage_buffers,
        uniform_buffers,
        textures,
    })
}

fn ensure_uniform_buffer(
    entry: &mut ComputeShaderEntry,
    gpu: &GpuDevice,
    buffer_store: &mut BufferStore,
) -> Result<Option<BufferHandle>, ComputeDispatchError> {
    if entry.uniform_layouts.is_empty() {
        return Ok(None);
    }
    if entry.uniform_data.is_empty() {
        return Ok(None);
    }

    let usage = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
    match entry.uniform_buffer {
        Some(buffer) => {
            if entry.uniform_dirty {
                buffer_store.write(gpu, buffer, 0, &entry.uniform_data)?;
                entry.uniform_dirty = false;
            }
            Ok(Some(buffer))
        }
        None => {
            let buffer =
                buffer_store.create_init(gpu, "compute_uniforms", &entry.uniform_data, usage);
            entry.uniform_buffer = Some(buffer);
            entry.uniform_dirty = false;
            Ok(Some(buffer))
        }
    }
}

fn create_compute_bind_group_layout(
    bind_groups: &mut BindGroupStore,
    gpu: &GpuDevice,
    plan: &DispatchPlan,
) -> Result<BindGroupLayoutHandle, ComputeDispatchError> {
    let mut entries = Vec::with_capacity(
        plan.storage_buffers.len() + plan.uniform_buffers.len() + plan.textures.len(),
    );
    for uniform in &plan.uniform_buffers {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: uniform.binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for storage in &plan.storage_buffers {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: storage.binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage {
                    read_only: storage.read_only,
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for texture in &plan.textures {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: texture.binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: texture_sample_type(texture.sample_type),
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.sort_by_key(|entry| entry.binding);
    ensure_unique_bindings(entries.iter().map(|entry| entry.binding))?;
    Ok(bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("compute_dispatch"),
            entries: &entries,
        },
    ))
}

fn create_compute_bind_group(
    bind_groups: &mut BindGroupStore,
    gpu: &GpuDevice,
    layout: BindGroupLayoutHandle,
    plan: &DispatchPlan,
    buffer_store: &BufferStore,
    texture_store: &TextureStore,
    sampler_cache: &SamplerCache,
) -> Result<crate::BindGroupHandle, ComputeDispatchError> {
    let mut entries = Vec::with_capacity(
        plan.storage_buffers.len() + plan.uniform_buffers.len() + plan.textures.len(),
    );
    for uniform in &plan.uniform_buffers {
        entries.push(BindGroupEntry::Buffer {
            binding: uniform.binding,
            handle: uniform.buffer,
        });
    }
    for storage in &plan.storage_buffers {
        entries.push(BindGroupEntry::Buffer {
            binding: storage.binding,
            handle: storage.buffer,
        });
    }
    for texture in &plan.textures {
        entries.push(BindGroupEntry::TextureView {
            binding: texture.binding,
            handle: texture.texture,
        });
    }
    entries.sort_by_key(|entry| match entry {
        BindGroupEntry::Buffer { binding, .. }
        | BindGroupEntry::TextureView { binding, .. }
        | BindGroupEntry::Sampler { binding, .. } => *binding,
    });
    ensure_unique_bindings(entries.iter().map(|entry| match entry {
        BindGroupEntry::Buffer { binding, .. }
        | BindGroupEntry::TextureView { binding, .. }
        | BindGroupEntry::Sampler { binding, .. } => *binding,
    }))?;
    bind_groups
        .create_group(
            gpu,
            layout,
            &entries,
            buffer_store,
            texture_store,
            sampler_cache,
        )
        .map_err(ComputeDispatchError::Gpu)
}

fn texture_sample_type(sample_type: ComputeTextureSampleType) -> wgpu::TextureSampleType {
    match sample_type {
        ComputeTextureSampleType::Float => wgpu::TextureSampleType::Float { filterable: false },
        ComputeTextureSampleType::Uint => wgpu::TextureSampleType::Uint,
        ComputeTextureSampleType::Sint => wgpu::TextureSampleType::Sint,
    }
}

fn ensure_unique_bindings(bindings: impl Iterator<Item = u32>) -> Result<(), ComputeDispatchError> {
    let mut last = None;
    for binding in bindings {
        if last == Some(binding) {
            return Err(ComputeDispatchError::DuplicateBinding { binding });
        }
        last = Some(binding);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_and_find_kernel() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            @group(0) @binding(0) var<storage, read_write> data: array<f32>;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {
                data[id.x] = data[id.x] * 2.0;
            }
        "#;
        let h = reg.load(source.to_string());
        assert_eq!(reg.find_kernel(h, "main"), Some(0));
        assert_eq!(reg.find_kernel(h, "nonexistent"), None);
        assert!(reg.get(h).unwrap().module.is_none());
    }

    #[test]
    fn parses_storage_and_uniform_bindings() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            struct Params {
                multiplier: f32,
            }
            @group(0) @binding(0) var<uniform> params: Params;
            @group(0) @binding(1) var<storage, read> input: array<u32>;
            @group(0) @binding(2) var<storage, read_write> output: array<u32>;

            @compute @workgroup_size(1)
            fn main() {}
        "#;

        let handle = reg.load(source.to_string());
        let entry = reg.get(handle).unwrap();

        assert_eq!(
            entry.uniform_layouts,
            vec![ComputeUniformLayout {
                name: "params".to_string(),
                binding: 0,
            }]
        );
        assert_eq!(
            entry.storage_buffer_layouts,
            vec![
                ComputeStorageBufferLayout {
                    name: "input".to_string(),
                    binding: 1,
                    read_only: true,
                },
                ComputeStorageBufferLayout {
                    name: "output".to_string(),
                    binding: 2,
                    read_only: false,
                },
            ]
        );
    }

    #[test]
    fn dispatch_queue_drain_preserves_pending_capacity() {
        let mut queue = ComputeDispatchQueue::new();
        queue.pending.reserve(4);
        let capacity = queue.pending.capacity();

        queue.push(PendingDispatch {
            shader_handle: ComputeShaderHandle::PLACEHOLDER,
            kernel_index: 0,
            groups: [1, 1, 1],
        });
        let drained = queue.drain();

        assert_eq!(drained.len(), 1);
        assert!(queue.pending.is_empty());
        assert_eq!(queue.pending.capacity(), capacity);
    }

    #[test]
    fn dispatch_rejects_unsupported_sampler_binding_without_panic() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let mut compute_buffers = ComputeBufferRegistry::new();
        let mut bind_groups = BindGroupStore::new();
        let mut buffer_store = BufferStore::new();
        let mut texture_store = TextureStore::new();
        let mut runtime_textures = Tex2DRegistry::new();
        let sampler_cache = SamplerCache::new();
        let mut pipeline_cache = PipelineCache::new();
        let mut queue = ComputeDispatchQueue::new();
        let source = r#"
            @group(0) @binding(0) var source_sampler: sampler;

            @compute @workgroup_size(1)
            fn main() {}
        "#;
        let shader = shaders
            .load_with_module(source.to_string(), gpu, &mut modules)
            .unwrap();
        queue.push(PendingDispatch {
            shader_handle: shader,
            kernel_index: 0,
            groups: [1, 1, 1],
        });

        let mut context = ComputeDispatchContext {
            gpu,
            shader_modules: &modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        let err = execute_compute_dispatches(
            &mut queue,
            &mut shaders,
            &mut compute_buffers,
            &mut context,
        )
        .unwrap_err();

        assert!(matches!(
            err,
            ComputeDispatchError::UnsupportedBinding { name, .. } if name == "source_sampler"
        ));
    }

    #[test]
    fn execute_dispatch_binds_runtime_texture() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let mut compute_buffers = ComputeBufferRegistry::new();
        let mut bind_groups = BindGroupStore::new();
        let mut buffer_store = BufferStore::new();
        let mut texture_store = TextureStore::new();
        let mut runtime_textures = Tex2DRegistry::new();
        let sampler_cache = SamplerCache::new();
        let mut pipeline_cache = PipelineCache::new();
        let mut queue = ComputeDispatchQueue::new();
        let source = r#"
            @group(0) @binding(0) var source_tex: texture_2d<f32>;
            @group(0) @binding(1) var<storage, read_write> output: array<u32>;

            @compute @workgroup_size(1)
            fn main() {
                let dims = textureDimensions(source_tex);
                output[0u] = dims.x;
                output[1u] = dims.y;
            }
        "#;
        let shader = shaders
            .load_with_module(source.to_string(), gpu, &mut modules)
            .unwrap();
        let texture = runtime_textures
            .create(2, 3, crate::RuntimeTextureFormat::RGBA8)
            .unwrap();
        let output = compute_buffers
            .create(2, 4, crate::ComputeBufferType::Default)
            .unwrap();
        assert!(shaders.set_texture_binding(shader, "source_tex", texture.to_bits()));
        assert!(shaders.set_buffer_binding(shader, "output", output.to_bits()));
        queue.push(PendingDispatch {
            shader_handle: shader,
            kernel_index: 0,
            groups: [1, 1, 1],
        });

        let mut context = ComputeDispatchContext {
            gpu,
            shader_modules: &modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
            .unwrap();
        assert!(compute_buffers
            .sync_gpu_to_cpu(output, gpu, &buffer_store)
            .unwrap());
        let values = compute_buffers
            .get_data(output)
            .unwrap()
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(values, vec![2, 3]);
        assert!(runtime_textures.get(texture).unwrap().gpu_texture.is_some());
    }

    #[test]
    fn dispatch_rejects_integer_sampled_texture_binding_without_panic() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let mut compute_buffers = ComputeBufferRegistry::new();
        let mut bind_groups = BindGroupStore::new();
        let mut buffer_store = BufferStore::new();
        let mut texture_store = TextureStore::new();
        let mut runtime_textures = Tex2DRegistry::new();
        let sampler_cache = SamplerCache::new();
        let mut pipeline_cache = PipelineCache::new();
        let mut queue = ComputeDispatchQueue::new();
        let source = r#"
            @group(0) @binding(0) var source_tex: texture_2d<u32>;

            @compute @workgroup_size(1)
            fn main() {
                _ = textureDimensions(source_tex);
            }
        "#;
        let shader = shaders
            .load_with_module(source.to_string(), gpu, &mut modules)
            .unwrap();
        let texture = runtime_textures
            .create(2, 2, crate::RuntimeTextureFormat::RGBA8)
            .unwrap();
        assert!(!shaders.set_texture_binding(shader, "source_tex", texture.to_bits()));
        queue.push(PendingDispatch {
            shader_handle: shader,
            kernel_index: 0,
            groups: [1, 1, 1],
        });

        let mut context = ComputeDispatchContext {
            gpu,
            shader_modules: &modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        let err = execute_compute_dispatches(
            &mut queue,
            &mut shaders,
            &mut compute_buffers,
            &mut context,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            ComputeDispatchError::UnsupportedBinding { name, .. } if name == "source_tex"
        ));
    }

    #[test]
    fn multi_kernel_dispatch_only_requires_used_bindings() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let mut compute_buffers = ComputeBufferRegistry::new();
        let mut bind_groups = BindGroupStore::new();
        let mut buffer_store = BufferStore::new();
        let mut texture_store = TextureStore::new();
        let mut runtime_textures = Tex2DRegistry::new();
        let sampler_cache = SamplerCache::new();
        let mut pipeline_cache = PipelineCache::new();
        let mut queue = ComputeDispatchQueue::new();
        let source = r#"
            @group(0) @binding(0) var<storage, read_write> first: array<u32>;
            @group(0) @binding(1) var<storage, read_write> second: array<u32>;

            @compute @workgroup_size(1)
            fn use_first(@builtin(global_invocation_id) id: vec3<u32>) {
                first[id.x] = first[id.x] + 10u;
            }

            @compute @workgroup_size(1)
            fn use_second(@builtin(global_invocation_id) id: vec3<u32>) {
                second[id.x] = second[id.x] + 20u;
            }
        "#;
        let shader = shaders
            .load_with_module(source.to_string(), gpu, &mut modules)
            .unwrap();
        let first = compute_buffers
            .create(1, 4, crate::ComputeBufferType::Default)
            .unwrap();
        assert!(compute_buffers.set_data(first, &1u32.to_le_bytes()));
        assert!(shaders.set_buffer_binding(shader, "first", first.to_bits()));
        queue.push(PendingDispatch {
            shader_handle: shader,
            kernel_index: shaders.find_kernel(shader, "use_first").unwrap(),
            groups: [1, 1, 1],
        });

        let mut context = ComputeDispatchContext {
            gpu,
            shader_modules: &modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
            .unwrap();
        assert!(compute_buffers
            .sync_gpu_to_cpu(first, gpu, &buffer_store)
            .unwrap());
        let value =
            u32::from_le_bytes(compute_buffers.get_data(first).unwrap().try_into().unwrap());
        assert_eq!(value, 11);
    }

    #[test]
    fn multi_kernel_binding_filter_follows_helper_calls() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let mut compute_buffers = ComputeBufferRegistry::new();
        let mut bind_groups = BindGroupStore::new();
        let mut buffer_store = BufferStore::new();
        let mut texture_store = TextureStore::new();
        let mut runtime_textures = Tex2DRegistry::new();
        let sampler_cache = SamplerCache::new();
        let mut pipeline_cache = PipelineCache::new();
        let mut queue = ComputeDispatchQueue::new();
        let source = r#"
            @group(0) @binding(0) var<storage, read_write> first: array<u32>;
            @group(0) @binding(1) var<storage, read_write> second: array<u32>;

            fn write_first() {
                first[0u] = first[0u] + 30u;
            }

            @compute @workgroup_size(1)
            fn use_first_indirectly() {
                write_first();
            }

            @compute @workgroup_size(1)
            fn use_second(@builtin(global_invocation_id) id: vec3<u32>) {
                second[id.x] = second[id.x] + 40u;
            }
        "#;
        let shader = shaders
            .load_with_module(source.to_string(), gpu, &mut modules)
            .unwrap();
        let first = compute_buffers
            .create(1, 4, crate::ComputeBufferType::Default)
            .unwrap();
        assert!(compute_buffers.set_data(first, &2u32.to_le_bytes()));
        assert!(shaders.set_buffer_binding(shader, "first", first.to_bits()));
        queue.push(PendingDispatch {
            shader_handle: shader,
            kernel_index: shaders.find_kernel(shader, "use_first_indirectly").unwrap(),
            groups: [1, 1, 1],
        });

        let mut context = ComputeDispatchContext {
            gpu,
            shader_modules: &modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        execute_compute_dispatches(&mut queue, &mut shaders, &mut compute_buffers, &mut context)
            .unwrap();
        assert!(compute_buffers
            .sync_gpu_to_cpu(first, gpu, &buffer_store)
            .unwrap());
        let value =
            u32::from_le_bytes(compute_buffers.get_data(first).unwrap().try_into().unwrap());
        assert_eq!(value, 32);
    }

    #[test]
    fn execute_dispatch_uploads_buffers_and_creates_pipeline() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut shaders = ComputeShaderRegistry::new();
        let mut compute_buffers = ComputeBufferRegistry::new();
        let mut bind_groups = BindGroupStore::new();
        let mut buffer_store = BufferStore::new();
        let mut texture_store = TextureStore::new();
        let mut runtime_textures = Tex2DRegistry::new();
        let sampler_cache = SamplerCache::new();
        let mut pipeline_cache = PipelineCache::new();
        let mut queue = ComputeDispatchQueue::new();
        let source = r#"
            @group(0) @binding(0) var<storage, read_write> data: array<u32>;

            @compute @workgroup_size(1)
            fn main(@builtin(global_invocation_id) id: vec3<u32>) {
                data[id.x] = data[id.x] + 1u;
            }
        "#;
        let shader = shaders
            .load_with_module(source.to_string(), gpu, &mut modules)
            .unwrap();
        let buffer = compute_buffers
            .create(4, 4, crate::ComputeBufferType::Default)
            .unwrap();
        let data = [1u32, 2, 3, 4]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        assert!(compute_buffers.set_data(buffer, &data));
        assert!(shaders.set_buffer_binding(shader, "data", buffer.to_bits()));
        queue.push(PendingDispatch {
            shader_handle: shader,
            kernel_index: 0,
            groups: [4, 1, 1],
        });

        let mut context = ComputeDispatchContext {
            gpu,
            shader_modules: &modules,
            bind_groups: &mut bind_groups,
            buffer_store: &mut buffer_store,
            texture_store: &mut texture_store,
            runtime_textures: &mut runtime_textures,
            sampler_cache: &sampler_cache,
            pipeline_cache: &mut pipeline_cache,
        };
        let executed = execute_compute_dispatches(
            &mut queue,
            &mut shaders,
            &mut compute_buffers,
            &mut context,
        )
        .unwrap();

        assert_eq!(executed, 1);
        assert!(compute_buffers
            .sync_gpu_to_cpu(buffer, gpu, &buffer_store)
            .unwrap());
        let values = compute_buffers
            .get_data(buffer)
            .unwrap()
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(values, vec![2, 3, 4, 5]);
        assert!(compute_buffers.get(buffer).unwrap().gpu_buffer.is_some());
        assert!(!compute_buffers.get(buffer).unwrap().dirty);
        let kernel = &shaders.get(shader).unwrap().kernels[0];
        assert!(kernel.bind_group_layout.is_some());
        assert!(kernel.pipeline.is_some());
    }

    #[test]
    fn load_with_module_creates_gpu_shader_module() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            @compute @workgroup_size(1)
            fn main() {}
        "#;

        let h = reg
            .load_with_module(source.to_string(), gpu, &mut modules)
            .expect("compute shader module should compile");

        let module = reg.get(h).unwrap().module.expect("module handle");
        assert!(modules.get(module).is_ok());
    }

    #[test]
    fn load_with_module_rejects_invalid_wgsl() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut reg = ComputeShaderRegistry::new();

        let result = reg.load_with_module("this is not wgsl".to_string(), gpu, &mut modules);

        assert!(matches!(result, Err(GpuError::ShaderCompilation(_))));
    }

    #[test]
    fn destroy_with_modules_removes_gpu_shader_module() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut modules = ShaderModuleStore::new();
        let mut reg = ComputeShaderRegistry::new();
        let h = reg
            .load_with_module(
                "@compute @workgroup_size(1)\nfn main() {}".to_string(),
                gpu,
                &mut modules,
            )
            .unwrap();
        let module = reg.get(h).unwrap().module.unwrap();

        assert!(reg.destroy_with_modules(h, &mut modules, None));
        assert!(modules.get(module).is_err());
    }

    #[test]
    fn multiple_kernels() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            @group(0) @binding(0) var<storage, read_write> data: array<f32>;

            @compute @workgroup_size(64)
            fn scale(@builtin(global_invocation_id) id: vec3u) {
                data[id.x] = data[id.x] * 2.0;
            }

            @compute @workgroup_size(32, 2)
            fn offset(@builtin(global_invocation_id) id: vec3u) {
                data[id.x] = data[id.x] + 1.0;
            }
        "#;
        let h = reg.load(source.to_string());
        assert_eq!(reg.find_kernel(h, "scale"), Some(0));
        assert_eq!(reg.find_kernel(h, "offset"), Some(1));
    }

    #[test]
    fn workgroup_size_parsing() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            @compute @workgroup_size(8, 8, 1)
            fn blur(@builtin(global_invocation_id) id: vec3u) {}
        "#;
        let h = reg.load(source.to_string());
        let entry = reg.get(h).unwrap();
        assert_eq!(entry.kernels[0].workgroup_size, [8, 8, 1]);
    }

    #[test]
    fn set_float_uniform() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            struct Params {
                multiplier: f32,
                count: u32,
            }
            @group(0) @binding(0) var<uniform> params: Params;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
        let h = reg.load(source.to_string());
        assert!(reg.set_float(h, "multiplier", 2.5));
        let entry = reg.get(h).unwrap();
        let &(offset, _) = entry.uniforms.get("multiplier").unwrap();
        let val = f32::from_le_bytes(entry.uniform_data[offset..offset + 4].try_into().unwrap());
        assert!((val - 2.5).abs() < 1e-6);
    }

    #[test]
    fn set_int_uniform() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            struct Params {
                count: u32,
            }
            @group(0) @binding(0) var<uniform> params: Params;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
        let h = reg.load(source.to_string());
        assert!(reg.set_int(h, "count", 42));
    }

    #[test]
    fn set_vector_uniform() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            struct Params {
                color: vec4f,
            }
            @group(0) @binding(0) var<uniform> params: Params;

            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
        let h = reg.load(source.to_string());
        assert!(reg.set_vector(h, "color", [1.0, 0.5, 0.25, 1.0]));
        let entry = reg.get(h).unwrap();
        let &(offset, _) = entry.uniforms.get("color").unwrap();
        let x = f32::from_le_bytes(entry.uniform_data[offset..offset + 4].try_into().unwrap());
        let w = f32::from_le_bytes(
            entry.uniform_data[offset + 12..offset + 16]
                .try_into()
                .unwrap(),
        );
        assert!((x - 1.0).abs() < 1e-6);
        assert!((w - 1.0).abs() < 1e-6);
    }

    #[test]
    fn set_param_nonexistent_name() {
        let mut reg = ComputeShaderRegistry::new();
        let source = r#"
            @compute @workgroup_size(64)
            fn main(@builtin(global_invocation_id) id: vec3u) {}
        "#;
        let h = reg.load(source.to_string());
        assert!(!reg.set_float(h, "nonexistent", 1.0));
    }

    #[test]
    fn destroy_and_stale_handle() {
        let mut reg = ComputeShaderRegistry::new();
        let source = "@compute @workgroup_size(1)\nfn main() {}";
        let h = reg.load(source.to_string());
        assert!(reg.destroy(h));
        assert!(reg.get(h).is_none());
        assert!(!reg.destroy(h));
    }

    #[test]
    fn handle_reuse_after_destroy() {
        let mut reg = ComputeShaderRegistry::new();
        let h1 = reg.load("@compute @workgroup_size(1)\nfn main() {}".to_string());
        reg.destroy(h1);
        let h2 = reg.load("@compute @workgroup_size(64)\nfn compute() {}".to_string());
        // h1 is stale
        assert!(reg.get(h1).is_none());
        assert!(reg.get(h2).is_some());
        assert_eq!(reg.find_kernel(h2, "compute"), Some(0));
    }
}
