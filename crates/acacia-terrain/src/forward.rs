use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use acacia_ecs::World;
use acacia_gpu::api::*;
use acacia_gpu::{BindGroupLayoutHandle, GpuDevice, GpuError};
use acacia_material::LightBuffer3D;
use acacia_render::{PipelineSlot, RenderFeature, RenderGraph, RenderingPath, RenderingPaths};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::render::{draw_terrain_passes, TerrainPassKind};
use crate::render_resources::TerrainRenderResources;

pub(crate) struct TerrainForwardFeature;

impl RenderFeature for TerrainForwardFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_forward"
    }

    fn name(&self) -> &str {
        "Terrain Forward"
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if graph.has_resource("albedo") || !graph.has_resource("hdr") {
            return;
        }
        let format = world
            .get_resource::<acacia_render::RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;
        graph.add_pass("terrain_forward", |builder| {
            builder.write_to("hdr");
            builder.read_depth("depth");
            builder.set_execute_with_world(move |ctx, world, res| {
                let Some(terrain) = world.get_resource::<TerrainRenderResources>() else {
                    return;
                };
                let Some(lights) = world.get_resource::<LightBuffer3D>() else {
                    return;
                };
                let Ok(layout) = res.bind_groups.get_layout(lights.bind_group_layout) else {
                    return;
                };
                let Ok(group) = res.bind_groups.get_group(lights.bind_group) else {
                    return;
                };
                let Some(pipeline) = terrain.forward.pipeline_for(
                    res.gpu,
                    &terrain,
                    layout,
                    lights.bind_group_layout,
                    format,
                ) else {
                    return;
                };
                ctx.pass().set_bind_group(3, group, &[]);
                draw_terrain_passes(
                    ctx,
                    world,
                    &terrain,
                    res.gpu,
                    TerrainPassKind::Forward(&pipeline),
                    None,
                    None,
                );
            });
        });
    }
}

type PipelineCache = HashMap<(TextureFormat, BindGroupLayoutHandle), Option<RenderPipeline>>;

pub(crate) struct TerrainForwardPipeline {
    shader: ShaderModule,
    pipelines: Mutex<PipelineCache>,
}

impl TerrainForwardPipeline {
    pub(crate) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let package = library.package(&VariantKey::new("terrain_forward", BTreeSet::new()))?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.terrain.forward.shader"),
            package,
        })?;
        Ok(Self {
            shader,
            pipelines: Mutex::new(HashMap::new()),
        })
    }

    fn pipeline_for(
        &self,
        gpu: &GpuDevice,
        terrain: &TerrainRenderResources,
        lights: &BindGroupLayout,
        light_layout: BindGroupLayoutHandle,
        format: TextureFormat,
    ) -> Option<RenderPipeline> {
        let mut pipelines = self
            .pipelines
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        pipelines.entry((format, light_layout)).or_insert_with(|| {
            self.create_pipeline(gpu, terrain, lights, format)
                .inspect_err(|error| tracing::error!(%error, "failed to build a terrain forward pipeline"))
                .ok()
        }).clone()
    }

    fn create_pipeline(
        &self,
        gpu: &GpuDevice,
        terrain: &TerrainRenderResources,
        lights: &BindGroupLayout,
        format: TextureFormat,
    ) -> Result<RenderPipeline, GpuError> {
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.terrain.forward.pipeline_layout"),
            bind_group_layouts: &[
                Some(&terrain.view_bgl),
                Some(&terrain.frame_ring_bgl),
                Some(&terrain.texture_bgl),
                Some(lights),
            ],
            immediate_size: 0,
        })?;
        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.terrain.forward.pipeline"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &self.shader,
                entry_point: Some("fs_forward_main"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::REPLACE),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(DepthStencilState {
                format: terrain.gbuffer_targets.depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Less),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState {
                count: terrain.gbuffer_targets.sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}
