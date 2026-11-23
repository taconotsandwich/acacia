use std::fmt;

use acacia_core::{CompareFunction, FrontFace};
use acacia_gpu::{
    BindGroupStore, CachedFragmentState, CachedRenderPipelineDesc, CachedVertexState, GpuBindGroupLayoutId, GpuDevice,
    GpuError, GpuRenderPipelineId, PipelineCache, ShaderModuleStore,
};
use acacia_mesh::SurfaceVertex;
use acacia_render::RenderTargetSettings;
use acacia_rhi::{
    BlendState, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, Face, MultisampleState,
    PrimitiveState, PrimitiveTopology, StencilState, TextureFormat,
};
use acacia_shader::{ShaderError, ShaderGraphMaster, ShaderVariantCache};

use super::ShaderGraphMaterial;
use crate::gbuffer_contract::gbuffer_color_targets;
use crate::material::AlphaMode;

#[derive(Clone, Copy)]
pub(crate) struct GraphPipelineLayouts {
    pub(crate) camera: GpuBindGroupLayoutId,
    pub(crate) empty: GpuBindGroupLayoutId,
    pub(crate) model: GpuBindGroupLayoutId,
}

#[derive(Debug)]
pub(crate) enum ShaderGraphPipelineError {
    ReflectionNotReady,
    BlendedPbr,
    Shader(ShaderError),
    Gpu(GpuError),
}

struct GraphPipelineState {
    label: &'static str,
    color_targets: Vec<Option<ColorTargetState>>,
    cull_mode: Option<Face>,
    depth_write_enabled: bool,
}

impl fmt::Display for ShaderGraphPipelineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReflectionNotReady => formatter.write_str("shader graph material reflection is not ready"),
            Self::BlendedPbr => formatter.write_str("blended PBR shader graphs are unsupported"),
            Self::Shader(error) => fmt::Display::fmt(error, formatter),
            Self::Gpu(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for ShaderGraphPipelineError {}

impl From<ShaderError> for ShaderGraphPipelineError {
    fn from(error: ShaderError) -> Self {
        Self::Shader(error)
    }
}

impl From<GpuError> for ShaderGraphPipelineError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_graph_pipeline(
    gpu: &GpuDevice,
    variants: &mut ShaderVariantCache,
    shader_modules: &mut ShaderModuleStore,
    pipelines: &mut PipelineCache,
    bind_groups: &BindGroupStore,
    material: &ShaderGraphMaterial,
    material_layout: GpuBindGroupLayoutId,
    layouts: GraphPipelineLayouts,
    target: RenderTargetSettings,
) -> Result<GpuRenderPipelineId, ShaderGraphPipelineError> {
    let master = material
        .reflection()
        .ok_or(ShaderGraphPipelineError::ReflectionNotReady)?
        .master;
    let state = graph_pipeline_state(master, material.alpha_mode, material.double_sided, target.hdr_format)?;

    let key = material.shader_key();
    let shader = variants.get_or_create(&key, gpu, shader_modules)?;
    let pipeline_layouts = [layouts.camera, layouts.empty, layouts.model, material_layout];
    let vertex_layout = SurfaceVertex::layout();

    let pipeline = pipelines.get_or_create_render(
        gpu,
        shader_modules,
        bind_groups,
        &CachedRenderPipelineDesc {
            label: state.label,
            layout: &pipeline_layouts,
            vertex: CachedVertexState {
                shader,
                entry_point: if material.uses_blend_pipeline() {
                    "vs_media"
                } else {
                    "vs_main"
                },
                buffers: std::slice::from_ref(&vertex_layout),
            },
            fragment: Some(CachedFragmentState {
                shader,
                entry_point: "fs_main",
                targets: &state.color_targets,
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                front_face: FrontFace::Ccw,
                cull_mode: state.cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: target.depth_format,
                depth_write_enabled: Some(state.depth_write_enabled),
                depth_compare: Some(CompareFunction::Less),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState {
                count: target.sample_count(),
                ..Default::default()
            },
        },
    )?;
    Ok(pipeline)
}

fn graph_pipeline_state(
    master: ShaderGraphMaster,
    alpha_mode: AlphaMode,
    double_sided: bool,
    hdr_format: TextureFormat,
) -> Result<GraphPipelineState, ShaderGraphPipelineError> {
    if master == ShaderGraphMaster::Pbr && alpha_mode == AlphaMode::Blend {
        return Err(ShaderGraphPipelineError::BlendedPbr);
    }
    let (label, depth_write_enabled) = match (master, alpha_mode) {
        (ShaderGraphMaster::Pbr, _) => ("shader_graph_gbuffer", true),
        (ShaderGraphMaster::Unlit, AlphaMode::Blend) => ("shader_graph_forward_blend", false),
        (ShaderGraphMaster::Unlit, AlphaMode::Opaque | AlphaMode::Cutoff(_)) => ("shader_graph_forward_opaque", true),
    };
    Ok(GraphPipelineState {
        label,
        color_targets: color_targets(master, alpha_mode, hdr_format),
        cull_mode: (!double_sided).then_some(Face::Back),
        depth_write_enabled,
    })
}

fn color_targets(
    master: ShaderGraphMaster,
    alpha_mode: AlphaMode,
    hdr_format: TextureFormat,
) -> Vec<Option<ColorTargetState>> {
    match master {
        ShaderGraphMaster::Pbr => gbuffer_color_targets(),
        ShaderGraphMaster::Unlit => vec![Some(ColorTargetState {
            format: hdr_format,
            blend: (alpha_mode == AlphaMode::Blend).then_some(BlendState::ALPHA_BLENDING),
            write_mask: ColorWrites::ALL,
        })],
    }
}

#[cfg(test)]
#[path = "../tests/shader_graph/pipeline/mod.rs"]
mod tests;
