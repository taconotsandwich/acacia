use acacia_gpu::api::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferSize,
    ColorTargetState, SamplerBindingType, TextureSampleType, TextureViewDimension,
};
use acacia_gpu::{
    BindGroupLayoutHandle, BindGroupStore, BlendComponent, BlendFactor, BlendOperation, BlendState,
    ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, Face, FragmentState,
    FrontFace, GpuDevice, MultisampleState, PipelineCache, PrimitiveState, PrimitiveTopology,
    RenderPipelineDescriptor, RenderPipelineHandle, ShaderModuleHandle, ShaderModuleStore,
    StencilState, VertexState,
};
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderTargetSettings;

use crate::{
    MaterialBlendMode, MaterialCullMode, MaterialDepthCompare, MaterialFrontFace, MaterialPass,
    MaterialPassPhase, MaterialProperty, MaterialShader,
};

pub(super) fn surface_passes(shader: &MaterialShader) -> impl Iterator<Item = &MaterialPass> {
    shader.passes.iter().filter(|pass| {
        matches!(
            pass.phase,
            MaterialPassPhase::Opaque | MaterialPassPhase::Transparent
        )
    })
}

pub(super) fn create_material_layout(
    gpu: &GpuDevice,
    bind_groups: &mut BindGroupStore,
    shader: &MaterialShader,
) -> BindGroupLayoutHandle {
    let mut entries = Vec::with_capacity(shader.properties.len() + shader.samplers.len() + 1);
    if shader.uniform_size > 0 {
        entries.push(BindGroupLayoutEntry {
            binding: 0,
            visibility: shader.uniform_visibility,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: BufferSize::new(u64::from(shader.uniform_size)),
            },
            count: None,
        });
    }
    for property in &shader.properties {
        if let MaterialProperty::Texture2d {
            binding,
            visibility,
            ..
        } = property
        {
            entries.push(BindGroupLayoutEntry {
                binding: *binding,
                visibility: *visibility,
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
        &BindGroupLayoutDescriptor {
            label: Some("authored_material"),
            entries: &entries,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn create_surface_pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderModuleStore,
    bind_groups: &BindGroupStore,
    pipelines: &mut PipelineCache,
    shader_module: ShaderModuleHandle,
    fixed_layouts: [BindGroupLayoutHandle; 4],
    material_layout: BindGroupLayoutHandle,
    target: RenderTargetSettings,
    pass: &MaterialPass,
) -> Result<RenderPipelineHandle, acacia_gpu::GpuError> {
    let layouts = crate::binding_layouts::GeometryLayouts {
        camera: fixed_layouts[0],
        scene: fixed_layouts[1],
        model: fixed_layouts[2],
        material: material_layout,
        instances: fixed_layouts[3],
    }
    .ordered();
    let vertex_layout = SurfaceVertex::layout();
    let color_targets = [Some(ColorTargetState {
        format: target.hdr_format,
        blend: blend_state(pass.blend),
        write_mask: ColorWrites::ALL,
    })];
    let fragment = pass
        .fragment_entry
        .as_deref()
        .map(|entry_point| FragmentState {
            shader: shader_module,
            entry_point,
            targets: &color_targets,
        });
    let label = format!("authored_material_{}", pass.name);
    pipelines.get_or_create_render(
        gpu,
        shaders,
        bind_groups,
        &RenderPipelineDescriptor {
            label: &label,
            layout: &layouts,
            vertex: VertexState {
                shader: shader_module,
                entry_point: &pass.vertex_entry,
                buffers: std::slice::from_ref(&vertex_layout),
            },
            fragment,
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                front_face: front_face(pass.front_face),
                cull_mode: cull_mode(pass.cull),
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: target.depth_format,
                depth_write_enabled: Some(pass.depth_write),
                depth_compare: Some(depth_compare(pass.depth_compare)),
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

fn cull_mode(value: MaterialCullMode) -> Option<Face> {
    match value {
        MaterialCullMode::None => None,
        MaterialCullMode::Front => Some(Face::Front),
        MaterialCullMode::Back => Some(Face::Back),
    }
}

fn front_face(value: MaterialFrontFace) -> FrontFace {
    match value {
        MaterialFrontFace::CounterClockwise => FrontFace::Ccw,
        MaterialFrontFace::Clockwise => FrontFace::Cw,
    }
}

fn depth_compare(value: MaterialDepthCompare) -> CompareFunction {
    match value {
        MaterialDepthCompare::Never => CompareFunction::Never,
        MaterialDepthCompare::Less => CompareFunction::Less,
        MaterialDepthCompare::LessEqual => CompareFunction::LessEqual,
        MaterialDepthCompare::Equal => CompareFunction::Equal,
        MaterialDepthCompare::GreaterEqual => CompareFunction::GreaterEqual,
        MaterialDepthCompare::Greater => CompareFunction::Greater,
        MaterialDepthCompare::NotEqual => CompareFunction::NotEqual,
        MaterialDepthCompare::Always => CompareFunction::Always,
    }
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
