use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferUsages, Handle,
    ShaderStages, TextureFormat as RhiTextureFormat, TextureSampleType, TextureViewDimension,
};

use crate::TextureStore;
use crate::buffer_store::BufferStore;
use crate::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry};
use crate::device::GpuDevice;
use crate::engine::{RuntimeRenderTextureState, texture_format_to_rhi};
use crate::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
use crate::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
use crate::shader_module_store::ShaderModuleStore;

use super::super::{ComputeDispatchError, ComputeShaderHandle, ComputeShaderRegistry};
use super::{
    check_storage_format, check_storage_runtime_render_texture, ensure_unique_bindings, storage_texture_binding,
    storage_texture_layout_entry, texture_sample_type,
};

/// Resource and uniform overrides supplied by a render-graph compute pass.
pub struct GraphComputeOverrides<'a> {
    pub buffers: &'a [(String, &'a crate::api::Buffer)],
    pub textures: &'a [(String, &'a crate::api::TextureView)],
    /// The pass's texture writes, each named after its graph texture: a
    /// write binds the storage texture binding of the same name.
    pub storage_textures: &'a [(String, &'a crate::api::TextureView, RhiTextureFormat)],
    pub floats: &'a [(String, f32)],
    pub vectors: &'a [(String, [f32; 4])],
    pub matrices: &'a [(String, [[f32; 4]; 4])],
}

/// Record a compute shader dispatch directly into an active render-graph
/// [`crate::api::ComputePass`], resolving graph buffers, graph textures,
/// pass globals, and fallback shader bindings. Each storage texture binding
/// takes the graph write of its name, else the render texture the shader's
/// storage texture binding names.
#[expect(
    clippy::too_many_arguments,
    reason = "bridges compute shader registry and active render-graph pass resources"
)]
pub fn record_compute_dispatch_into_pass(
    pass: &mut crate::api::ComputePass<'_>,
    gpu: &GpuDevice,
    shader_modules: &ShaderModuleStore,
    shaders: &ComputeShaderRegistry,
    compute_buffers: Option<&ComputeBufferRegistry>,
    buffer_store: &BufferStore,
    texture_store: &TextureStore,
    runtime_textures: Option<&RuntimeTextureRegistry>,
    runtime_render_textures: Option<&RuntimeRenderTextureRegistry>,
    shader_handle: ComputeShaderHandle,
    kernel_name: &str,
    groups: [u32; 3],
    overrides: &GraphComputeOverrides<'_>,
) -> Result<(), ComputeDispatchError> {
    let entry = shaders
        .get(shader_handle)
        .ok_or(ComputeDispatchError::InvalidShaderHandle)?;
    let module_id = entry.module.ok_or(ComputeDispatchError::MissingShaderModule)?;
    let module = shader_modules.get(module_id).map_err(ComputeDispatchError::Gpu)?;
    let kernel = entry
        .kernels
        .iter()
        .find(|k| k.name == kernel_name)
        .ok_or(ComputeDispatchError::InvalidKernelIndex)?;
    let active_bindings = &kernel.bindings;

    // Build uniform payload with per-pass global overrides patched in.
    let mut uniform_bytes = entry.uniform_data.clone();
    let mut uniform_buf_owned: Option<crate::api::Buffer> = None;
    let active_uniform_layouts: Vec<_> = entry
        .uniform_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
        .collect();
    if !active_uniform_layouts.is_empty() {
        for (name, value) in overrides.floats {
            if let Some(&(offset, size)) = entry.uniforms.get(name)
                && size >= 4
                && offset + 4 <= uniform_bytes.len()
            {
                uniform_bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        for (name, value) in overrides.vectors {
            if let Some(&(offset, size)) = entry.uniforms.get(name)
                && size >= 16
                && offset + 16 <= uniform_bytes.len()
            {
                uniform_bytes[offset..offset + 16].copy_from_slice(bytemuck::bytes_of(value));
            }
        }
        for (name, value) in overrides.matrices {
            if let Some(&(offset, size)) = entry.uniforms.get(name)
                && size >= 64
                && offset + 64 <= uniform_bytes.len()
            {
                uniform_bytes[offset..offset + 64].copy_from_slice(bytemuck::bytes_of(value));
            }
        }
        if uniform_bytes.is_empty() {
            return Err(ComputeDispatchError::EmptyUniformData {
                name: active_uniform_layouts[0].name.clone(),
            });
        }
        let buf = gpu
            .create_buffer_init(&crate::api::BufferInitDescriptor {
                label: Some("render_graph_compute_uniforms"),
                contents: &uniform_bytes,
                usage: BufferUsages::UNIFORM,
            })
            .map_err(ComputeDispatchError::Gpu)?;
        uniform_buf_owned = Some(buf);
    }

    // Resolve storage buffers (named graph override -> ComputeBufferRegistry -> positional graph buffer).
    let mut resolved_buffers: Vec<(u32, bool, &crate::api::Buffer)> = Vec::new();
    let mut next_positional_buffer = 0usize;
    for layout in entry
        .storage_buffer_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
    {
        let resolved = overrides
            .buffers
            .iter()
            .find(|(name, _)| name == &layout.name)
            .map(|(_, buf)| *buf)
            .or_else(|| {
                let bits = entry.buffer_bindings.get(&layout.name)?;
                let handle = Handle::<ComputeBufferEntry>::from_bits(*bits)?;
                let cb = compute_buffers?.get(handle)?;
                let gpu_id = cb.gpu_buffer?;
                buffer_store.get(gpu_id).ok()
            })
            .or_else(|| {
                let entry_buf = overrides.buffers.get(next_positional_buffer).map(|(_, buf)| *buf);
                next_positional_buffer += 1;
                entry_buf
            })
            .ok_or_else(|| ComputeDispatchError::MissingBufferBinding {
                name: layout.name.clone(),
            })?;
        resolved_buffers.push((layout.binding, layout.read_only, resolved));
    }

    // Resolve textures (named graph override -> shader texture binding -> positional graph texture).
    let mut resolved_textures: Vec<(u32, TextureSampleType, &crate::api::TextureView)> = Vec::new();
    let mut next_positional_texture = 0usize;
    for layout in entry
        .texture_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
    {
        let sample_type = texture_sample_type(&layout.name, layout.sample_type)?;
        let resolved = overrides
            .textures
            .iter()
            .find(|(name, _)| name == &layout.name)
            .map(|(_, view)| *view)
            .or_else(|| {
                let binding = entry.texture_bindings.get(&layout.name)?;
                let gpu_id = match texture_ref_parts(binding.texture) {
                    TextureRefParts::Nil => return None,
                    TextureRefParts::RuntimeTexture(bits) => {
                        let handle = Handle::<RuntimeTextureEntry>::from_bits(bits)?;
                        let rt = runtime_textures?.get(handle)?;
                        crate::engine::RuntimeTextureState::of(rt).gpu_texture?
                    }
                    TextureRefParts::RuntimeRenderTexture(bits) => {
                        let handle = Handle::<RuntimeRenderTextureEntry>::from_bits(bits)?;
                        let rt = runtime_render_textures?.get(handle)?;
                        RuntimeRenderTextureState::of(rt).color_texture?
                    }
                    TextureRefParts::Texture(_) | TextureRefParts::RenderTexture(_) => binding.resolved?,
                };
                texture_store.view(gpu_id).ok()
            })
            .or_else(|| {
                let tex = overrides.textures.get(next_positional_texture).map(|(_, view)| *view);
                next_positional_texture += 1;
                tex
            })
            .ok_or_else(|| ComputeDispatchError::MissingTextureBinding {
                name: layout.name.clone(),
            })?;
        resolved_textures.push((layout.binding, sample_type, resolved));
    }

    // Build layout entries and bind group entries.
    let mut layout_entries: Vec<BindGroupLayoutEntry> = Vec::new();
    for uniform in &active_uniform_layouts {
        layout_entries.push(BindGroupLayoutEntry {
            binding: uniform.binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for &(binding, read_only, _) in &resolved_buffers {
        layout_entries.push(BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for &(binding, sample_type, _) in &resolved_textures {
        layout_entries.push(BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    // Resolve storage textures (graph write named after the binding -> RuntimeRenderTextureRegistry).
    let mut resolved_storage_textures: Vec<(u32, &crate::api::TextureView)> = Vec::new();
    let mut written_runtime_render_textures: Vec<Handle<RuntimeRenderTextureEntry>> = Vec::new();
    for layout in entry
        .storage_texture_layouts
        .iter()
        .filter(|layout| active_bindings.contains(&layout.binding))
    {
        let view = match overrides
            .storage_textures
            .iter()
            .find(|(name, ..)| name == &layout.name)
        {
            Some(&(_, view, format)) => {
                check_storage_format(layout, format)?;
                view
            }
            None => {
                let handle = storage_texture_binding(entry, layout)?;
                let invalid = || ComputeDispatchError::InvalidStorageTextureHandle {
                    name: layout.name.clone(),
                };
                let texture = runtime_render_textures
                    .and_then(|textures| textures.get(handle))
                    .ok_or_else(invalid)?;
                check_storage_runtime_render_texture(layout, texture)?;
                let color_texture = RuntimeRenderTextureState::of(texture)
                    .color_texture
                    .ok_or_else(invalid)?;
                written_runtime_render_textures.push(handle);
                texture_store.view(color_texture).map_err(|_| invalid())?
            }
        };
        layout_entries.push(storage_texture_layout_entry(
            layout.binding,
            texture_format_to_rhi(layout.format),
        ));
        resolved_storage_textures.push((layout.binding, view));
    }

    layout_entries.sort_by_key(|entry| entry.binding);
    ensure_unique_bindings(layout_entries.iter().map(|entry| entry.binding))?;

    let bind_group_layout = if !layout_entries.is_empty() {
        Some(
            gpu.create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(layout_entries).with_label("render_graph_compute_bgl"),
            )
            .map_err(ComputeDispatchError::Gpu)?,
        )
    } else {
        None
    };

    let layout_slice = bind_group_layout.as_ref().map(Some);
    let pipeline_layout = gpu
        .create_pipeline_layout(&crate::api::PipelineLayoutDescriptor {
            label: Some("render_graph_compute_pl"),
            bind_group_layouts: layout_slice.as_slice(),
            immediate_size: 0,
        })
        .map_err(ComputeDispatchError::Gpu)?;

    let pipeline = gpu
        .create_compute_pipeline(&crate::api::ComputePipelineDescriptor {
            label: Some("render_graph_compute_pipeline"),
            layout: Some(&pipeline_layout),
            module,
            entry_point: Some(kernel_name),
            compilation_options: crate::api::PipelineCompilationOptions::default(),
            cache: None,
        })
        .map_err(ComputeDispatchError::Gpu)?;

    let bind_group = if let Some(layout) = bind_group_layout.as_ref() {
        let mut bg_entries: Vec<crate::api::BindGroupEntry<'_>> = Vec::new();
        if let Some(ref uniform_buf) = uniform_buf_owned {
            for uniform in &active_uniform_layouts {
                bg_entries.push(crate::api::BindGroupEntry {
                    binding: uniform.binding,
                    resource: uniform_buf.as_entire_binding(),
                });
            }
        }
        for &(binding, _, buf) in &resolved_buffers {
            bg_entries.push(crate::api::BindGroupEntry {
                binding,
                resource: buf.as_entire_binding(),
            });
        }
        for &(binding, _, view) in &resolved_textures {
            bg_entries.push(crate::api::BindGroupEntry {
                binding,
                resource: crate::api::BindingResource::TextureView(view),
            });
        }
        for &(binding, view) in &resolved_storage_textures {
            bg_entries.push(crate::api::BindGroupEntry {
                binding,
                resource: crate::api::BindingResource::TextureView(view),
            });
        }
        bg_entries.sort_by_key(|entry| entry.binding);
        Some(
            gpu.create_bind_group(&crate::api::BindGroupDescriptor {
                label: Some("render_graph_compute_bg"),
                layout,
                entries: &bg_entries,
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
            })
            .map_err(ComputeDispatchError::Gpu)?,
        )
    } else {
        None
    };

    pass.set_pipeline(&pipeline);
    if let Some(ref bg) = bind_group {
        pass.set_bind_group(0, bg, &[]);
    }
    pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
    if let Some(runtime_render_textures) = runtime_render_textures {
        for handle in written_runtime_render_textures {
            runtime_render_textures.mark_written_shared(handle);
        }
    }
    Ok(())
}
