//! Shared depth-aware composition of atmosphere and authored volumetric fog.
use std::sync::{Arc, Mutex};

use acacia_ecs::{Resource, World};
use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, BindingResource};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError};
use acacia_render::{RenderTargetSettings, VirtualResourceId, engine::RhiRenderGraph};
use acacia_render3d::SceneCameraBuffer;
use acacia_rhi::{TextureAspect, TextureFormat, TextureViewDescriptor};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

mod pipeline;
pub(crate) use pipeline::ApplyGpu;

const LUMINANCE: &str = "atmosphere_aerial_luminance";
const TRANSMITTANCE: &str = "atmosphere_aerial_transmittance";
const FOG: &str = "volumetric_volume";

#[derive(Clone, Copy, PartialEq, Eq)]
struct ApplyTarget {
    color: TextureFormat,
    depth: TextureFormat,
    samples: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Media {
    atmosphere: bool,
    fog: bool,
}

impl Media {
    fn from_inputs(has: impl Fn(&str) -> bool) -> Self {
        Self {
            atmosphere: has(LUMINANCE) && has(TRANSMITTANCE),
            fog: has(FOG),
        }
    }
}

#[derive(Default)]
pub(crate) struct ApplyCache {
    device: Option<GpuDeviceId>,
    pub(crate) pipelines: Vec<Arc<ApplyGpu>>,
}

pub fn warm_atmosphere_apply(world: &World) -> Result<(), acacia_render::PipelineWarmupError> {
    let Some(plan) = world.get_resource::<acacia_render::CurrentPipelineWarmTarget>() else {
        return Ok(());
    };
    let Some(pass) = plan.pass("atmosphere_apply") else {
        return Ok(());
    };
    let media = Media::from_inputs(|name| pass.reads.iter().any(|read| read == name));
    if !media.atmosphere && !media.fog {
        return Ok(());
    }
    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return Ok(());
    };
    if world.get_resource::<SceneCameraBuffer>().is_none() {
        return Ok(());
    }
    let Some(cache) = world.get_resource::<AtmosphereApplyPipelines>() else {
        return Ok(());
    };
    let shaders =
        world
            .get_resource::<ShaderVariantCache>()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked atmosphere-apply shader packages missing",
            ))?;
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let &(color, samples) = pass
        .colors
        .first()
        .ok_or(acacia_render::PipelineWarmupError::MissingResource(
            "atmosphere-apply warm pass has no color target",
        ))?;
    let target = ApplyTarget {
        color,
        depth: pass.depth.map_or(settings.depth_format, |(format, _)| format),
        samples,
    };
    cache.get(&gpu, shaders.library(), target, media)?;
    Ok(())
}

/// Device-owned compositor pipelines, shared by sky and standalone fog.
#[derive(Default)]
pub struct AtmosphereApplyPipelines {
    pub(crate) cache: Mutex<ApplyCache>,
}

impl Resource for AtmosphereApplyPipelines {}

impl AtmosphereApplyPipelines {
    /// Install the shared cache independently of tone mapping or a sky.
    pub fn install(world: &mut World) {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::default());
        }
    }

    fn get(
        &self,
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        target: ApplyTarget,
        media: Media,
    ) -> Result<Arc<ApplyGpu>, ShaderError> {
        let mut cache = self.cache.lock().expect("atmosphere pipeline cache");
        if cache.device != Some(gpu.id()) {
            *cache = ApplyCache {
                device: Some(gpu.id()),
                ..Default::default()
            };
        }
        if let Some(pipeline) = cache
            .pipelines
            .iter()
            .find(|pipeline| pipeline.target == target && pipeline.media == media)
        {
            return Ok(Arc::clone(pipeline));
        }
        let pipeline = Arc::new(ApplyGpu::new(gpu, library, target, media)?);
        crate::pipeline_cache::BUILD_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        cache.pipelines.push(Arc::clone(&pipeline));
        Ok(pipeline)
    }
}

/// Apply media after the sky and the scene-color snapshot, when present.
/// The last of those features schedules this pass; standalone fog schedules
/// it itself. Neither medium requires the other to be present.
pub fn build_atmosphere_apply(graph: &mut RhiRenderGraph, world: &World) {
    let scene = graph.scene_color().to_owned();
    if !graph.has_resource(&scene) || !graph.has_resource("depth") {
        return;
    }
    let media = Media::from_inputs(|name| graph.has_resource(name));
    if !media.atmosphere && !media.fog {
        return;
    }
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = ApplyTarget {
        color: settings.hdr_format,
        depth: settings.depth_format,
        samples: graph.sample_count(),
    };
    let mut inputs = vec![("depth", 1)];
    if media.atmosphere {
        inputs.extend([(LUMINANCE, 2), (TRANSMITTANCE, 3)]);
    }
    if media.fog {
        inputs.push((FOG, 5));
    }
    let snapshot_ready = graph.has_resource("scene_color_ready");
    // Let the graph record the color dependency between multiply and add.
    for (component, name) in ["atmosphere_apply_transmittance", "atmosphere_apply"]
        .into_iter()
        .enumerate()
    {
        let inputs = inputs.clone();
        graph.add_pass(name, |builder| {
            if snapshot_ready {
                builder.read_buffer("scene_color_ready");
            }
            let declared_inputs: Vec<(VirtualResourceId, u32, bool)> = inputs
                .iter()
                .map(|(name, binding)| (builder.read(name), *binding, *name == "depth"))
                .collect();
            if target.samples > 1 {
                builder.read_depth("depth");
            }
            builder.write_color(&scene, target.color);
            builder.set_execute_with_world(move |context, world, resources| {
                let Some(camera) = world.get_resource::<SceneCameraBuffer>() else {
                    return;
                };
                let Some(cache) = world.get_resource::<AtmosphereApplyPipelines>() else {
                    return;
                };
                let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
                    return;
                };
                let mut draw = || -> Result<(), ShaderError> {
                    let pipeline = cache.get(resources.gpu, shaders.library(), target, media)?;
                    let mut views = Vec::new();
                    for &(id, binding, is_depth) in &declared_inputs {
                        let handle = resources
                            .allocations
                            .texture_handle(id)
                            .ok_or_else(|| GpuError::Command("missing atmosphere input".into()))?;
                        let view = resources.textures.texture(handle)?.create_view(&TextureViewDescriptor {
                            aspect: if is_depth {
                                TextureAspect::DepthOnly
                            } else {
                                TextureAspect::All
                            },
                            ..Default::default()
                        });
                        views.push((binding, view));
                    }
                    let mut entries = vec![
                        BindGroupEntry {
                            binding: 0,
                            resource: resources.buffers.get(camera.0)?.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 4,
                            resource: BindingResource::Sampler(&pipeline.sampler),
                        },
                    ];
                    entries.extend(views.iter().map(|(binding, view)| BindGroupEntry {
                        binding: *binding,
                        resource: BindingResource::TextureView(view),
                    }));
                    let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("atmosphere apply"),
                        layout: &pipeline.layout,
                        entries: &entries,
                    })?;
                    let pass = context.pass();
                    pass.set_bind_group(0, &group, &[]);
                    pass.set_pipeline(&pipeline.surface[component]);
                    pass.draw(0..3, 0..1);
                    if let Some(background) = &pipeline.background {
                        pass.set_pipeline(&background[component]);
                        pass.draw(0..3, 0..1);
                    }
                    Ok(())
                };
                if let Err(error) = draw() {
                    tracing::error!("Atmosphere apply: {error}");
                }
            });
        });
    }
}
