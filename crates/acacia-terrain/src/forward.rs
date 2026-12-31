use std::collections::BTreeSet;
use std::sync::Mutex;

use acacia_core::CompareFunction;
use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuBindGroupLayoutId, GpuDevice, api::ShaderArtifactPackage};
use acacia_material::{CameraUniformBuffer, LightingGroup, LightingInputs, LightingVariant};
use acacia_render::RenderPassEvent;
use acacia_render::{AcaciaRenderFeature, PipelineSlot, RenderingPath, RenderingPaths};
use acacia_rhi::{
    BlendState, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, MultisampleState, PrimitiveState,
    PrimitiveTopology, StencilState, TextureFormat,
};
use acacia_shader::{ShaderError, ShaderLibrary, TargetPipelines, VariantKey};

use crate::render::{TerrainPassKind, draw_terrain_passes};
use crate::render_resources::TerrainRenderResources;

pub(crate) struct AcaciaTerrainForwardFeature;

impl AcaciaRenderFeature for AcaciaTerrainForwardFeature {
    fn id(&self) -> &'static str {
        "acacia::terrain_forward"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        300
    }

    fn name(&self) -> &str {
        "Terrain Forward"
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let scene = graph.scene_color().to_owned();
            if graph.has_resource("albedo") || !graph.has_resource(&scene) {
                return;
            }
            let format = world
                .get_resource::<acacia_render::RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;
            graph.add_pass("terrain_forward", |builder| {
                builder.write_to(&scene);
                builder.read_depth("depth");
                let lighting = LightingInputs::read(builder);
                builder.set_execute_with_world(move |ctx, world, res| {
                    let Some(terrain) = world.get_resource::<TerrainRenderResources>() else {
                        return;
                    };
                    let Some(camera) = world.get_resource::<CameraUniformBuffer>() else {
                        return;
                    };
                    let Some(group) = world.get_resource::<LightingGroup>() else {
                        return;
                    };
                    let cookies_active = world
                        .get_resource::<acacia_material::LightCookies3D>()
                        .is_some_and(|cookies| cookies.is_active());
                    let variant = group.layouts.variant(
                        res.gpu,
                        crate::pipeline::terrain_fragment_texture_count(),
                        false,
                        cookies_active,
                    );
                    if cookies_active {
                        group.log_cookie_budget_drops(res.gpu, false, variant);
                    }
                    let lighting_key = group.layouts.layout(variant);
                    let Ok(camera_layout) = res.bind_groups.get_layout(camera.layout) else {
                        return;
                    };
                    let Ok(lighting_layout) = res.bind_groups.get_layout(lighting_key) else {
                        return;
                    };
                    let Ok(camera_group) = res.bind_groups.get_group(camera.bind_group) else {
                        return;
                    };
                    let Some(lighting_group) = lighting.bind(world, res, variant) else {
                        return;
                    };
                    let layouts = ForwardLayouts {
                        camera: camera_layout,
                        lighting: lighting_layout,
                        camera_key: camera.layout,
                        lighting_key,
                        variant,
                    };
                    let Some(pipeline) = terrain.forward.pipeline_for(res.gpu, &terrain, layouts, format) else {
                        return;
                    };
                    ctx.pass().set_bind_group(0, camera_group, &[]);
                    ctx.pass().set_bind_group(1, &lighting_group, &[]);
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
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaTerrainForwardFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}

struct ForwardLayouts<'a> {
    camera: &'a BindGroupLayout,
    lighting: &'a BindGroupLayout,
    camera_key: GpuBindGroupLayoutId,
    lighting_key: GpuBindGroupLayoutId,
    variant: LightingVariant,
}

/// The colour format and the camera and lighting layouts a pass draws with.
type ForwardTarget = (TextureFormat, GpuBindGroupLayoutId, GpuBindGroupLayoutId);

pub(crate) struct TerrainForwardPipeline {
    shader: ShaderModule,
    shadowed_package: ShaderArtifactPackage,
    cookies_package: ShaderArtifactPackage,
    shadowed_cookies_package: ShaderArtifactPackage,
    pipelines: Mutex<TargetPipelines<ForwardTarget, RenderPipeline>>,
}

impl TerrainForwardPipeline {
    pub(crate) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let package = library.package(&VariantKey::new(
            "terrain_forward",
            BTreeSet::from(["TERRAIN_FORWARD".to_owned()]),
        ))?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.terrain.forward.shader"),
            package,
        })?;
        Ok(Self {
            shader,
            shadowed_package: library
                .package(&VariantKey::new(
                    "terrain_forward",
                    BTreeSet::from(["TERRAIN_FORWARD".to_owned(), "HAS_SHADOWS".to_owned()]),
                ))?
                .clone(),
            cookies_package: library
                .package(&VariantKey::new(
                    "terrain_forward",
                    BTreeSet::from(["TERRAIN_FORWARD".to_owned(), "HAS_COOKIES".to_owned()]),
                ))?
                .clone(),
            shadowed_cookies_package: library
                .package(&VariantKey::new(
                    "terrain_forward",
                    BTreeSet::from([
                        "TERRAIN_FORWARD".to_owned(),
                        "HAS_SHADOWS".to_owned(),
                        "HAS_COOKIES".to_owned(),
                    ]),
                ))?
                .clone(),
            pipelines: Mutex::default(),
        })
    }

    fn pipeline_for(
        &self,
        gpu: &GpuDevice,
        terrain: &TerrainRenderResources,
        layouts: ForwardLayouts<'_>,
        format: TextureFormat,
    ) -> Option<RenderPipeline> {
        let mut pipelines = self.pipelines.lock().unwrap_or_else(|error| error.into_inner());
        pipelines.get_or_build(
            (format, layouts.camera_key, layouts.lighting_key),
            || self.create_pipeline(gpu, terrain, layouts, format),
            |error| tracing::error!(%error, "failed to build a terrain forward pipeline"),
        )
    }

    fn create_pipeline(
        &self,
        gpu: &GpuDevice,
        terrain: &TerrainRenderResources,
        layouts: ForwardLayouts<'_>,
        format: TextureFormat,
    ) -> Result<RenderPipeline, ShaderError> {
        let selected = match layouts.variant {
            LightingVariant::ShadowedCookies | LightingVariant::ShadowedCookiesReflections => {
                Some(gpu.create_shader_module(&ShaderModuleDescriptor {
                    label: Some("acacia.terrain.forward.shadowed_cookies.shader"),
                    package: &self.shadowed_cookies_package,
                })?)
            }
            LightingVariant::Shadowed | LightingVariant::ShadowedReflections => {
                Some(gpu.create_shader_module(&ShaderModuleDescriptor {
                    label: Some("acacia.terrain.forward.shadowed.shader"),
                    package: &self.shadowed_package,
                })?)
            }
            LightingVariant::UnshadowedCookies | LightingVariant::UnshadowedCookiesReflections => {
                Some(gpu.create_shader_module(&ShaderModuleDescriptor {
                    label: Some("acacia.terrain.forward.cookies.shader"),
                    package: &self.cookies_package,
                })?)
            }
            LightingVariant::Lights | LightingVariant::Unshadowed | LightingVariant::UnshadowedReflections => None,
        };
        let shader = selected.as_ref().unwrap_or(&self.shader);
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.terrain.forward.pipeline_layout"),
            bind_group_layouts: &[
                Some(layouts.camera),
                Some(layouts.lighting),
                Some(&terrain.frame_ring_bgl),
                Some(&terrain.texture_bgl),
            ],
            immediate_size: 0,
        })?;
        Ok(gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.terrain.forward.pipeline"),
            layout: Some(&layout),
            vertex: VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: shader,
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
        })?)
    }
}

#[cfg(test)]
#[path = "tests/forward/mod.rs"]
mod tests;
