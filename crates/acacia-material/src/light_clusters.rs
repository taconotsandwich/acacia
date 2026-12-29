//! The light clusters: one compute pass per view lists the lights reaching
//! each screen tile and depth slice, every directional light first, and
//! every lit pass shades the lights its pixel's cluster lists.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::{SettingBlock, SettingSchema};
use acacia_ecs::World;
use acacia_gpu::api::{BindGroupLayout, ComputePipeline, ShaderArtifactPackage};
use acacia_gpu::{GpuBindGroupLayoutId, GpuDevice, GpuDeviceId};
use acacia_render::RenderPassEvent;
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{setting_u32, u32_field};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPaths};
use acacia_render3d::render_camera_3d;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::light_buffer::{LightBuffer3D, MAX_LIGHTS_3D};

mod parameters;
use parameters::ClusterParameters;

const WORKGROUP_SIZE: u32 = 64;

#[derive(Debug, Clone)]
pub struct LightClustersConfig {
    pub tile_size: u32,
    pub cluster_count_z: u32,
    pub max_lights_per_cluster: u32,
}

impl Default for LightClustersConfig {
    fn default() -> Self {
        Self {
            tile_size: 16,
            cluster_count_z: 24,
            max_lights_per_cluster: 64,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightClusterParamsGpu {
    pub tile_size: u32,
    pub tile_count_x: u32,
    pub tile_count_y: u32,
    pub cluster_count_z: u32,
    pub max_lights_per_cluster: u32,
    pub light_count: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub near_plane: f32,
    pub far_plane: f32,
    pub reflection_probe_count: u32,
    pub _pad1: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightClusterGpu {
    pub offset: u32,
    pub count: u32,
    pub probe_offset: u32,
    pub probe_count: u32,
}

/// Clones share the clustering pipeline.
#[derive(Clone)]
pub struct AcaciaLightClustersFeature {
    config: LightClustersConfig,
    pipeline: Arc<ClusterPipelineCache>,
    parameters: Arc<ClusterParameters>,
}

impl AcaciaLightClustersFeature {
    pub fn new() -> Self {
        Self {
            config: LightClustersConfig::default(),
            pipeline: Arc::default(),
            parameters: Arc::default(),
        }
    }

    pub fn with_config(config: LightClustersConfig) -> Self {
        Self {
            config: sanitize_config(config),
            pipeline: Arc::default(),
            parameters: Arc::default(),
        }
    }

    pub fn config(&self) -> &LightClustersConfig {
        &self.config
    }

    /// How many times this feature and its clones built the clustering
    /// pipeline. It stays at one while the device and the camera and light
    /// bind group layouts stay the same.
    pub fn cluster_pipeline_builds(&self) -> u32 {
        self.pipeline.builds.load(Ordering::Relaxed)
    }

    /// The cluster grid for a `viewport_width` x `viewport_height` view. Its
    /// depth slices span the clip planes of the camera `world` renders from,
    /// the planes its depth buffer and camera uniforms use.
    fn cluster_params(&self, viewport_width: u32, viewport_height: u32, world: &World) -> LightClusterParamsGpu {
        let (near_plane, far_plane) = camera_clip_planes(world);
        LightClusterParamsGpu {
            tile_size: self.config.tile_size,
            tile_count_x: div_ceil(viewport_width, self.config.tile_size).max(1),
            tile_count_y: div_ceil(viewport_height, self.config.tile_size).max(1),
            cluster_count_z: self.config.cluster_count_z,
            max_lights_per_cluster: self.config.max_lights_per_cluster,
            light_count: MAX_LIGHTS_3D as u32,
            viewport_width,
            viewport_height,
            near_plane,
            far_plane,
            reflection_probe_count: if world
                .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
                .is_some_and(|output| output.capture)
            {
                0
            } else {
                world
                    .get_resource::<crate::reflections::ReflectionLighting>()
                    .map_or(0, |lighting| lighting.count)
            },
            _pad1: 0,
        }
    }
}

impl Default for AcaciaLightClustersFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaLightClustersFeature {
    fn id(&self) -> &'static str {
        "acacia::light_clusters"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PrePasses)
    }

    fn order(&self) -> i32 {
        100
    }

    // Every lit pass, deferred and forward, shades the lights its pixel's
    // cluster lists, so every path draws with the clusters and needs them.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::ALL
    }

    fn name(&self) -> &str {
        "Light Clusters"
    }

    fn description(&self) -> &str {
        "Lists the lights reaching each cluster of the view for every lit pass"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let params = self.cluster_params(graph.viewport_width(), graph.viewport_height(), world);
            let cluster_count = params
                .tile_count_x
                .saturating_mul(params.tile_count_y)
                .saturating_mul(params.cluster_count_z)
                .max(1);
            let clusters_size = u64::from(cluster_count).saturating_mul(std::mem::size_of::<LightClusterGpu>() as u64);
            let indices_size = u64::from(cluster_count)
                .saturating_mul(u64::from(
                    self.config.max_lights_per_cluster + params.reflection_probe_count,
                ))
                .saturating_mul(std::mem::size_of::<u32>() as u64);
            let parameters = world
                .get_resource::<acacia_render::CurrentViewHistory>()
                .map(|history| history.state().get_or_default::<ClusterParameters>())
                .unwrap_or_else(|| Arc::clone(&self.parameters));
            graph.import_buffer("light_cluster_params", parameters.buffer(params));
            let pipeline_cache = Arc::clone(&self.pipeline);
            graph.add_compute_pass("light_clusters", |b| {
                let params_id = b.read_buffer("light_cluster_params");
                let clusters_id = b.write_buffer(
                    "light_clusters",
                    acacia_rhi::BufferUsages::STORAGE,
                    clusters_size.max(std::mem::size_of::<LightClusterGpu>() as u64),
                );
                let indices_id = b.write_buffer(
                    "light_cluster_indices",
                    acacia_rhi::BufferUsages::STORAGE,
                    indices_size.max(std::mem::size_of::<u32>() as u64),
                );
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                        tracing::warn!("light_clusters: CameraUniformBuffer missing");
                        return;
                    };
                    let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
                        tracing::warn!("light_clusters: LightBuffer3D missing");
                        return;
                    };

                    let Some(params_buffer) = res.allocations.buffer(params_id, res.buffers) else {
                        return;
                    };
                    let Some(clusters_handle) = res.allocations.buffer_handle(clusters_id) else {
                        return;
                    };
                    let Some(indices_handle) = res.allocations.buffer_handle(indices_id) else {
                        return;
                    };

                    let Ok(camera_layout) = res.bind_groups.get_layout(camera_ub.layout) else {
                        return;
                    };
                    let Ok(light_layout) = res.bind_groups.get_layout(light_buffer.bind_group_layout) else {
                        return;
                    };
                    let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                        return;
                    };
                    let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                        return;
                    };
                    let Ok(clusters_buffer) = res.buffers.get(clusters_handle) else {
                        return;
                    };
                    let Ok(indices_buffer) = res.buffers.get(indices_handle) else {
                        return;
                    };

                    let key = ClusterPipelineKey {
                        device: res.gpu.id(),
                        scene_layouts: [camera_ub.layout, light_buffer.bind_group_layout],
                    };
                    let Some(cluster) = pipeline_cache.for_world(world, res.gpu, key, [camera_layout, light_layout])
                    else {
                        return;
                    };

                    let reflections = world.get_resource::<crate::reflections::ReflectionLighting>();
                    let reflection_table = reflections
                        .as_deref()
                        .filter(|_| params.reflection_probe_count > 0)
                        .map_or(&cluster.empty_probes, |lighting| &lighting.table);
                    let Ok(cluster_bg) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("light_clusters_compute"),
                        layout: &cluster.cluster_layout,
                        entries: &[
                            buffer_entry(0, params_buffer),
                            buffer_entry(1, clusters_buffer),
                            buffer_entry(2, indices_buffer),
                            buffer_entry(3, reflection_table),
                        ],
                    }) else {
                        tracing::warn!("light_clusters: cluster bind group creation failed");
                        return;
                    };

                    let pass = ctx.pass();
                    pass.set_pipeline(&cluster.pipeline);
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, light_bg, &[]);
                    pass.set_bind_group(2, &cluster_bg, &[]);
                    pass.dispatch_workgroups(div_ceil(cluster_count, WORKGROUP_SIZE), 1, 1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaLightClustersFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("light_buffer".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer("light_cluster_params".into()),
            PipelineSlot::Buffer("light_clusters".into()),
            PipelineSlot::Buffer("light_cluster_indices".into()),
        ]
    }

    fn warm(
        &self,
        world: &World,
        _path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        let (Some(gpu), Some(groups), Some(camera), Some(lights)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<acacia_gpu::BindGroupStore>(),
            world.get_resource::<CameraUniformBuffer>(),
            world.get_resource::<LightBuffer3D>(),
        ) else {
            return Ok(());
        };
        let key = ClusterPipelineKey {
            device: gpu.id(),
            scene_layouts: [camera.layout, lights.bind_group_layout],
        };
        let layouts = [
            groups.get_layout(camera.layout)?,
            groups.get_layout(lights.bind_group_layout)?,
        ];
        self.pipeline.for_world(world, &gpu, key, layouts).ok_or(
            acacia_render::PipelineWarmupError::MissingResource("light clustering pipeline preparation failed"),
        )?;
        Ok(())
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                u32_field("tile_size", 16, 1, None),
                u32_field("cluster_count_z", 24, 1, None),
                u32_field("max_lights_per_cluster", 64, 1, None),
            ],
        )
        .expect("light cluster settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        *self = Self::with_config(LightClustersConfig {
            tile_size: setting_u32(settings, "tile_size")?,
            cluster_count_z: setting_u32(settings, "cluster_count_z")?,
            max_lights_per_cluster: setting_u32(settings, "max_lights_per_cluster")?,
        });
        Ok(())
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::ALL
    }

    fn clusters_lights(&self) -> bool {
        true
    }
}

/// The clustering compute pipeline, built by the first pass that runs and
/// reused by every later frame and camera. It is built on one device against
/// the camera and light bind group layouts, so a new device or a change to
/// either layout rebuilds it.
#[derive(Default)]
struct ClusterPipelineCache {
    slot: Mutex<Option<Arc<ClusterPipeline>>>,
    builds: AtomicU32,
}

/// What a clustering pipeline was built for.
#[derive(Clone, Copy, PartialEq)]
struct ClusterPipelineKey {
    device: GpuDeviceId,
    /// The camera and light bind group layouts.
    scene_layouts: [GpuBindGroupLayoutId; 2],
}

struct ClusterPipeline {
    key: ClusterPipelineKey,
    cluster_layout: BindGroupLayout,
    pipeline: ComputePipeline,
    empty_probes: acacia_gpu::api::Buffer,
}

impl ClusterPipelineCache {
    fn for_world(
        &self,
        world: &World,
        gpu: &GpuDevice,
        key: ClusterPipelineKey,
        layouts: [&BindGroupLayout; 2],
    ) -> Option<Arc<ClusterPipeline>> {
        self.get_or_build(key, || {
            let Some(shader_package) = world
                .get_resource::<acacia_shader::ShaderVariantCache>()
                .and_then(|cache| crate::shader_package::fixed(cache.library(), "light_clusters").ok())
            else {
                tracing::warn!("light_clusters: baked shader package missing");
                return None;
            };
            build_cluster_pipeline(gpu, key, layouts, &shader_package)
        })
    }
    /// The pipeline built for `key`, building it with `build` when there is
    /// none yet or the key changed. A failed build is retried on the next
    /// frame.
    fn get_or_build(
        &self,
        key: ClusterPipelineKey,
        build: impl FnOnce() -> Option<ClusterPipeline>,
    ) -> Option<Arc<ClusterPipeline>> {
        let mut slot = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = slot.as_ref().filter(|cached| cached.key == key) {
            return Some(Arc::clone(cached));
        }
        let built = Arc::new(build()?);
        self.builds.fetch_add(1, Ordering::Relaxed);
        *slot = Some(Arc::clone(&built));
        Some(built)
    }
}

/// Build the clustering pipeline. Its first two bind groups are the camera
/// and light groups `layouts` describe, and the third is the cluster group.
fn build_cluster_pipeline(
    device: &GpuDevice,
    key: ClusterPipelineKey,
    layouts: [&BindGroupLayout; 2],
    shader_package: &ShaderArtifactPackage,
) -> Option<ClusterPipeline> {
    let [camera_layout, light_layout] = layouts;
    let Ok(cluster_layout) = device.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            storage_entry(0, true),
            storage_entry(1, false),
            storage_entry(2, false),
            acacia_rhi::BindGroupLayoutEntry {
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                ..storage_entry(3, true)
            },
        ])
        .with_label("light_clusters_compute"),
    ) else {
        tracing::warn!("light_clusters: cluster layout creation failed");
        return None;
    };
    let Ok(pipeline_layout) = device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("light_clusters_pipeline_layout"),
        bind_group_layouts: &[Some(camera_layout), Some(light_layout), Some(&cluster_layout)],
        immediate_size: 0,
    }) else {
        tracing::warn!("light_clusters: pipeline layout creation failed");
        return None;
    };
    let Ok(shader) = device.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some("light_clusters"),
        package: shader_package,
    }) else {
        tracing::warn!("light_clusters: shader package creation failed");
        return None;
    };
    let Ok(pipeline) = device.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
        label: Some("light_clusters"),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some("cs_main"),
        compilation_options: Default::default(),
        cache: None,
    }) else {
        tracing::warn!("light_clusters: compute pipeline creation failed");
        return None;
    };
    let empty_probes = device
        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("cluster_empty_reflection_probes"),
            contents: bytemuck::bytes_of(&crate::reflections::GpuReflectionTable::default()),
            usage: acacia_rhi::BufferUsages::UNIFORM,
        })
        .ok()?;
    Some(ClusterPipeline {
        empty_probes,
        key,
        cluster_layout,
        pipeline,
    })
}

/// The near and far planes of the camera `world` renders from, or those of a
/// default camera when there is none.
fn camera_clip_planes(world: &World) -> (f32, f32) {
    let camera = render_camera_3d(world).map(|(_, camera, _)| camera).unwrap_or_default();
    (camera.lens().near_clip, camera.lens().far_clip)
}

fn sanitize_config(config: LightClustersConfig) -> LightClustersConfig {
    LightClustersConfig {
        tile_size: config.tile_size.max(1),
        cluster_count_z: config.cluster_count_z.max(1),
        max_lights_per_cluster: config.max_lights_per_cluster.max(1),
    }
}

fn div_ceil(value: u32, divisor: u32) -> u32 {
    value.saturating_add(divisor.saturating_sub(1)) / divisor.max(1)
}

fn storage_entry(binding: u32, read_only: bool) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::COMPUTE,
        ty: acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn buffer_entry(binding: u32, buffer: &acacia_gpu::api::Buffer) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

const _: () = assert!(std::mem::size_of::<LightClusterParamsGpu>() == 48);
const _: () = assert!(std::mem::size_of::<LightClusterGpu>() == 16);

#[cfg(test)]
#[path = "tests/light_clusters/mod.rs"]
mod tests;
