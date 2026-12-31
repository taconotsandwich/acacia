use std::collections::HashMap;

use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_loader::AssetServer;
use acacia_render::material::{MaterialBlendMode, MaterialPass, MaterialPassTag, MaterialShader};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, ColorTargetState, ColorWrites, MultisampleState, PrimitiveState, SamplerBindingType,
    TextureFormat, TextureSampleType, TextureViewDimension,
};
use acacia_shader::{Shader, ShaderVariantCache};

use super::{CachedShader, ShaderCacheKey, UIMaterialGpuState, UIMaterialPassError};

impl UIMaterialGpuState {
    pub(super) fn ensure_shader(
        &mut self,
        gpu: &GpuDevice,
        assets: &AssetServer,
        shaders: &ShaderVariantCache,
        shader: &MaterialShader,
    ) -> Result<ShaderCacheKey, String> {
        let declared = shader
            .render
            .explicit_passes()
            .ok_or("UI materials require explicit passes; pbr and unlit surfaces are 3D only")?;
        let ui_passes: Vec<MaterialPass> = declared
            .iter()
            .filter(|pass| pass.tag == MaterialPassTag::UI)
            .cloned()
            .collect();
        if ui_passes.is_empty() {
            return Err("material shader has no pass tagged 'ui'".to_string());
        }
        let shader_asset = assets
            .load::<Shader>(shader.shader.id())
            .get()
            .ok_or_else(|| "material WGSL shader asset is not loaded yet".to_string())?;
        let key = ShaderCacheKey {
            descriptor_digest: shader.descriptor_digest,
            wgsl_key: acacia_shader::engine::shader_key(&shader_asset).clone(),
        };
        if self.shaders.contains_key(&key) {
            return Ok(key);
        }
        let package = shaders
            .library()
            .package(&key.wgsl_key)
            .map_err(|error| format!("missing UI material shader variant '{}': {error}", key.wgsl_key.shader))?;
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some(&key.wgsl_key.shader),
                package,
            })
            .map_err(|error| format!("create UI material shader module: {error}"))?;
        let group1_layout = create_group1_layout(gpu, shader)?;
        let group0_layout = &self.device.as_ref().expect("ensured").group0_layout;
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("ui_material_pipeline_layout"),
                bind_group_layouts: &[Some(group0_layout), Some(&group1_layout)],
                immediate_size: 0,
            })
            .map_err(|error| format!("create UI material pipeline layout: {error}"))?;
        self.shaders.insert(
            key.clone(),
            CachedShader {
                module,
                group1_layout,
                pipeline_layout,
                passes: ui_passes,
                pipelines: HashMap::new(),
            },
        );
        Ok(key)
    }

    pub(super) fn ensure_pipelines(
        &mut self,
        gpu: &GpuDevice,
        _group0_layout: &BindGroupLayout,
        key: &ShaderCacheKey,
        format: TextureFormat,
    ) -> Result<Vec<RenderPipeline>, UIMaterialPassError> {
        let Some(shader) = self.shaders.get_mut(key) else {
            return Ok(Vec::new());
        };
        if let Some(existing) = shader.pipelines.get(&format) {
            return Ok(existing.clone());
        }
        let mut created = Vec::with_capacity(shader.passes.len());
        for pass in &shader.passes {
            let label = format!("ui_material_{}_{format:?}", pass.name);
            let color_targets = [Some(ColorTargetState {
                format,
                blend: blend_state(pass.blend),
                write_mask: ColorWrites::ALL,
            })];
            let pipeline = gpu
                .create_render_pipeline(&RenderPipelineDescriptor {
                    label: Some(&label),
                    layout: Some(&shader.pipeline_layout),
                    vertex: VertexState {
                        module: &shader.module,
                        entry_point: Some(&pass.vertex_entry),
                        compilation_options: PipelineCompilationOptions::default(),
                        buffers: &[],
                    },
                    primitive: PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: MultisampleState::default(),
                    fragment: pass.fragment_entry.as_deref().map(|entry| FragmentState {
                        module: &shader.module,
                        entry_point: Some(entry),
                        compilation_options: PipelineCompilationOptions::default(),
                        targets: &color_targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
                .map_err(|source| UIMaterialPassError::CreatePipeline { label, source })?;
            created.push(pipeline);
        }
        shader.pipelines.insert(format, created.clone());
        Ok(created)
    }
}

fn create_group1_layout(gpu: &GpuDevice, shader: &MaterialShader) -> Result<BindGroupLayout, String> {
    let mut entries = Vec::with_capacity(shader.properties.len() + shader.samplers.len() + 1);
    if shader.uniform_size > 0 {
        entries.push(BindGroupLayoutEntry {
            binding: 0,
            visibility: shader.uniform_visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: (u64::from(shader.uniform_size) > 0).then_some(u64::from(shader.uniform_size)),
            },
            count: None,
        });
    }
    for prop in &shader.properties {
        if let Some(texture) = prop.texture {
            entries.push(BindGroupLayoutEntry {
                binding: texture.binding,
                visibility: texture.visibility,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        }
    }
    for sampler in &shader.samplers {
        entries.push(BindGroupLayoutEntry {
            binding: sampler.binding,
            visibility: sampler.visibility,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        });
    }
    entries.sort_by_key(|entry| entry.binding);
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries).with_label("ui_material_group1_bgl"))
        .map_err(|error| format!("create UI material group(1) layout: {error}"))
}

fn blend_state(value: MaterialBlendMode) -> Option<BlendState> {
    match value {
        MaterialBlendMode::Opaque => None,
        MaterialBlendMode::Alpha => Some(BlendState::ALPHA_BLENDING),
        MaterialBlendMode::Premultiplied => Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        MaterialBlendMode::Additive => Some(BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::SrcAlpha,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        }),
    }
}
