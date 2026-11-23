use acacia_gpu::{
    BindGroupStore, GpuBindGroupLayoutId, GpuDevice, GpuRenderPipelineId, GpuShaderModuleId, PipelineCache,
    ShaderModuleStore,
    pipeline_cache::{CachedFragmentState, CachedRenderPipelineDesc, CachedVertexState},
};
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderTargetSettings;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ColorTargetState,
    SamplerBindingType, TextureSampleType, TextureViewDimension,
};
use acacia_rhi::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, ColorWrites, DepthBiasState, DepthStencilState, Face,
    MultisampleState, PrimitiveState, PrimitiveTopology, StencilState,
};

use acacia_render::material::{MaterialBlendMode, MaterialCullMode, MaterialPass, MaterialPassTag, MaterialShader};

/// The passes the 3D renderer draws: those tagged opaque or transparent. It
/// skips every other tag.
pub(super) fn surface_passes(shader: &MaterialShader) -> impl Iterator<Item = &MaterialPass> {
    shader
        .render
        .explicit_passes()
        .into_iter()
        .flatten()
        .filter(|pass| pass.tag == MaterialPassTag::OPAQUE || pass.tag == MaterialPassTag::TRANSPARENT)
}

pub(super) fn create_material_layout(
    gpu: &GpuDevice,
    bind_groups: &mut BindGroupStore,
    shader: &MaterialShader,
) -> GpuBindGroupLayoutId {
    let mut entries = Vec::with_capacity(shader.properties.len() + shader.samplers.len() + 1);
    if shader.uniform_size > 0 {
        entries.push(BindGroupLayoutEntry {
            binding: 0,
            visibility: shader.uniform_visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: {
                    let size = u64::from(shader.uniform_size);
                    (size > 0).then_some(size)
                },
            },
            count: None,
        });
    }
    for property in &shader.properties {
        if let Some(texture) = property.texture {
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
    bind_groups.create_layout(
        gpu,
        &BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("authored_material"),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn create_surface_pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderModuleStore,
    bind_groups: &BindGroupStore,
    pipelines: &mut PipelineCache,
    shader_module: GpuShaderModuleId,
    fixed_layouts: [GpuBindGroupLayoutId; 3],
    material_layout: GpuBindGroupLayoutId,
    target: RenderTargetSettings,
    pass: &MaterialPass,
) -> Result<GpuRenderPipelineId, acacia_gpu::GpuError> {
    let layouts = crate::binding_layouts::GeometryLayouts {
        camera: fixed_layouts[0],
        scene: fixed_layouts[1],
        model: fixed_layouts[2],
        material: material_layout,
    }
    .ordered();
    let vertex_layout = SurfaceVertex::layout();
    let color_targets = [Some(ColorTargetState {
        format: target.hdr_format,
        blend: blend_state(pass.blend),
        write_mask: ColorWrites::ALL,
    })];
    let fragment = pass.fragment_entry.as_deref().map(|entry_point| CachedFragmentState {
        shader: shader_module,
        entry_point,
        targets: &color_targets,
    });
    let label = format!("authored_material_{}", pass.name);
    pipelines.get_or_create_render(
        gpu,
        shaders,
        bind_groups,
        &CachedRenderPipelineDesc {
            label: &label,
            layout: &layouts,
            vertex: CachedVertexState {
                shader: shader_module,
                entry_point: &pass.vertex_entry,
                buffers: std::slice::from_ref(&vertex_layout),
            },
            fragment,
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                front_face: pass.front_face,
                cull_mode: cull_mode(pass.cull),
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: target.depth_format,
                depth_write_enabled: Some(pass.depth_write),
                depth_compare: Some(pass.depth_compare),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState {
                count: target.sample_count(),
                ..Default::default()
            },
        },
    )
}

pub(crate) fn cull_mode(value: MaterialCullMode) -> Option<Face> {
    match value {
        MaterialCullMode::None => None,
        MaterialCullMode::Front => Some(Face::Front),
        MaterialCullMode::Back => Some(Face::Back),
    }
}

pub(crate) fn blend_state(value: MaterialBlendMode) -> Option<BlendState> {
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
