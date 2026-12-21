//! The water surfaces drawn into each 3D view's scene colour and depth,
//! through copies of what the scene drew before them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_core::CompareFunction;
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroup, BindGroupLayout, ComputePass, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_material::PipelineTarget;
use acacia_render::RenderPassEvent;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::motion::{MOTION, MOTION_FORMAT};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer as FramePipeline, PipelineSlot, RenderResources, RenderTargetSettings,
    ResourceSizing, engine::RhiRenderGraph,
};
use acacia_rhi::{
    ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, MultisampleState, PrimitiveState,
    PrimitiveTopology, StencilState,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::WaterGpuFields;
use super::scene::{SCENE_COLOR, SCENE_COLOR_FORMAT, SCENE_DEPTH, SCENE_DEPTH_FORMAT};

pub(crate) const WATER_FEATURE_ID: &str = "acacia::water";
const COLOR_TARGET: &str = "hdr";
const DEPTH_TARGET: &str = "depth";
/// The features of a 3D frame that draw its opaque scene and its depth.
const OPAQUE_FEATURE_IDS: [&str; 2] = ["acacia::opaque", "acacia::gbuffer"];

/// Cells along a clipmap level's side, as `GRID` in `water/surface.wgsl`.
const GRID: u32 = 64;
/// Clipmap levels, each twice the spacing of the one inside it.
const LEVELS: u32 = 16;
/// The vertices of level 0's two triangles per cell.
const LEVEL_ZERO_VERTICES: u32 = 6 * GRID * GRID;
/// The vertices of a ring level: its cells less the hole the level inside
/// it fills.
const RING_VERTICES: u32 = 6 * (GRID * GRID - GRID * GRID / 4);

/// The water pipelines, built for one set of render targets: the fog over
/// the view from under a surface, and the surfaces.
pub(crate) struct SurfacePipeline {
    target: PipelineTarget,
    motion: bool,
    fog: RenderPipeline,
    pipeline: RenderPipeline,
    reset: Option<RenderPipeline>,
}

impl SurfacePipeline {
    /// The pipeline reading the camera, the lights, a surface and the
    /// scene's copies by `layouts`, drawing into the targets of `settings`.
    pub(crate) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        layouts: [&BindGroupLayout; 4],
        settings: &RenderTargetSettings,
        motion: bool,
    ) -> Result<Self, ShaderError> {
        let mut defines = BTreeSet::new();
        if motion {
            defines.insert("HAS_MOTION".to_owned());
        }
        let package = library.package(&VariantKey::new("water_surface", defines))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("water/surface.wgsl"),
            package,
        })?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("water surface"),
            bind_group_layouts: &layouts.map(Some),
            immediate_size: 0,
        })?;
        let mut targets = vec![Some(ColorTargetState {
            format: settings.hdr_format,
            blend: None,
            write_mask: ColorWrites::ALL,
        })];
        if motion {
            targets.push(Some(ColorTargetState {
                format: MOTION_FORMAT,
                blend: None,
                write_mask: ColorWrites::ALL,
            }));
        }
        let make = |label, [vertex, fragment]: [&str; 2], depth_write: bool, depth_compare| {
            let mut targets = targets.clone();
            if motion && !depth_write {
                // Fullscreen underwater fog changes colour without owning surface depth.
                targets[1].as_mut().expect("motion target").write_mask = ColorWrites::empty();
            }
            gpu.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    buffers: &[],
                    compilation_options: PipelineCompilationOptions::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    targets: &targets,
                    compilation_options: PipelineCompilationOptions::default(),
                }),
                // Waves can turn either face of a cell to the eye, so
                // nothing is culled.
                primitive: PrimitiveState {
                    topology: PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(DepthStencilState {
                    format: settings.depth_format,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(depth_compare),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    count: settings.sample_count(),
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        Ok(Self {
            target: PipelineTarget::of(settings),
            motion,
            reset: motion
                .then(|| {
                    make(
                        "water surface without prior deformation",
                        ["vs_reset", "fs_main"],
                        true,
                        CompareFunction::Less,
                    )
                })
                .transpose()?,
            // Over every pixel, leaving the depth to the scene.
            fog: make("water fog", ["vs_fog", "fs_fog"], false, CompareFunction::Always)?,
            pipeline: make("water surface", ["vs_main", "fs_main"], true, CompareFunction::Less)?,
        })
    }

    /// Whether the pipeline draws into the targets of `settings`.
    pub(crate) fn draws_into(&self, settings: &RenderTargetSettings, motion: bool) -> bool {
        self.target == PipelineTarget::of(settings) && self.motion == motion
    }

    /// Draw each of `surfaces` as one clipmap around the eye of the view
    /// `camera` holds, lit by `lights`, over the scene `scene` copies, and
    /// first the fog of the surface the eye is under.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        [camera, lights, scene]: [&BindGroup; 3],
        surfaces: &[(&BindGroup, bool)],
    ) {
        pass.set_pipeline(&self.fog);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, lights, &[]);
        pass.set_bind_group(3, scene, &[]);
        for (surface, _) in surfaces {
            pass.set_bind_group(2, *surface, &[]);
            pass.draw(0..3, 0..1);
        }
        for (surface, valid) in surfaces {
            let pipeline = if *valid {
                &self.pipeline
            } else {
                self.reset.as_ref().unwrap_or(&self.pipeline)
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, *surface, &[]);
            pass.draw(0..LEVEL_ZERO_VERTICES, 0..1);
            pass.draw(LEVEL_ZERO_VERTICES..LEVEL_ZERO_VERTICES + RING_VERTICES, 0..LEVELS - 1);
        }
    }
}

/// Draws the world's water surfaces into the scene colour and depth, while
/// the world has water to draw.
pub(crate) struct AcaciaWaterFeature {
    drawn: Arc<AtomicBool>,
}

impl AcaciaRenderFeature for AcaciaWaterFeature {
    fn id(&self) -> &'static str {
        WATER_FEATURE_ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Transparents)
    }

    fn order(&self) -> i32 {
        200
    }

    fn name(&self) -> &str {
        "Water"
    }

    fn is_active(&self) -> bool {
        self.drawn.load(Ordering::Relaxed)
    }

    fn description(&self) -> &str {
        "Draws the water surfaces into the scene colour and depth"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let hdr_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .hdr_format;
            let motion = graph.has_resource(MOTION)
                && world
                    .get_resource::<CurrentRenderCameraOutput>()
                    .is_some_and(|output| output.motion_vectors);
            // The water draws into the scene colour and depth, so it reads
            // copies of them: the latest scene colour and, resolved when the
            // frame is multisampled, the depth.
            graph.add_compute_pass("water_scene", |builder| {
                let scene = builder.read_scene_color();
                let depth = builder.read(DEPTH_TARGET);
                let color_copy = builder.write_color_sized(
                    SCENE_COLOR,
                    SCENE_COLOR_FORMAT,
                    ResourceSizing::Matching {
                        resource: scene,
                        scale: 1.0,
                    },
                );
                let depth_copy = builder.write_color_sized(
                    SCENE_DEPTH,
                    SCENE_DEPTH_FORMAT,
                    ResourceSizing::Matching {
                        resource: scene,
                        scale: 1.0,
                    },
                );
                let ids = super::scene::CopyIds {
                    scene,
                    depth,
                    color_copy,
                    depth_copy,
                };
                builder.set_compute_execute_with_world(move |context, world, resources| {
                    if let Some(fields) = world.get_resource::<WaterGpuFields>() {
                        copy_scene(&fields, context.pass(), resources, ids);
                    }
                });
            });
            graph.add_pass("water", |builder| {
                let scene_ids = super::scene::SceneIds {
                    color: builder.read(SCENE_COLOR),
                    depth: builder.read(SCENE_DEPTH),
                };
                // Depth tested and written: what draws or samples depth after
                // the water sees it, through a resolve of its own when the frame
                // is multisampled.
                builder.read_depth(DEPTH_TARGET);
                builder.write_color(COLOR_TARGET, hdr_format);
                if motion {
                    builder.write_color(MOTION, MOTION_FORMAT);
                }
                builder.set_execute_with_world(move |context, world, resources| {
                    if let Some(fields) = world.get_resource::<WaterGpuFields>() {
                        fields.draw(context.pass(), world, resources, motion, scene_ids);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaWaterFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(COLOR_TARGET.into()),
            PipelineSlot::Depth(DEPTH_TARGET.into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color(COLOR_TARGET.into()),
            PipelineSlot::Depth(DEPTH_TARGET.into()),
        ]
    }
}

fn copy_scene(
    fields: &WaterGpuFields,
    pass: &mut ComputePass<'_>,
    resources: &RenderResources<'_>,
    ids: super::scene::CopyIds,
) {
    if let Err(error) = fields.copy_scene(pass, resources, ids) {
        tracing::error!("water scene copy failed: {error}");
    }
}

/// Add the water pass to a 3D frame pipeline that lacks it. The pass stays
/// where its event puts it and draws while `drawn` holds.
pub(crate) fn add_water_feature(world: &mut World, drawn: &Arc<AtomicBool>) {
    let Some(pipeline) = world.get_resource_mut::<FramePipeline>() else {
        return;
    };
    if OPAQUE_FEATURE_IDS.iter().any(|id| pipeline.has_feature(id)) && !pipeline.has_feature(WATER_FEATURE_ID) {
        pipeline.add_feature(Box::new(AcaciaWaterFeature {
            drawn: Arc::clone(drawn),
        }));
    }
}

#[cfg(test)]
#[path = "../tests/gpu/draw/mod.rs"]
mod tests;
