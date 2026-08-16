use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::light_buffer::{LightBuffer3D, MAX_LIGHTS_3D};

const WORKGROUP_SIZE: u32 = 64;

#[derive(Debug, Clone)]
pub struct ForwardPlusConfig {
    pub tile_size: u32,
    pub cluster_count_z: u32,
    pub max_lights_per_cluster: u32,
}

impl Default for ForwardPlusConfig {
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
pub struct ForwardPlusParamsGpu {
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
    pub _pad0: u32,
    pub _pad1: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ForwardPlusClusterGpu {
    pub offset: u32,
    pub count: u32,
    pub _pad0: u32,
    pub _pad1: u32,
}

pub struct ForwardPlusLightingFeature {
    config: ForwardPlusConfig,
}

impl ForwardPlusLightingFeature {
    pub fn new() -> Self {
        Self {
            config: ForwardPlusConfig::default(),
        }
    }

    pub fn with_config(config: ForwardPlusConfig) -> Self {
        Self {
            config: sanitize_config(config),
        }
    }

    pub fn config(&self) -> &ForwardPlusConfig {
        &self.config
    }
}

impl Default for ForwardPlusLightingFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for ForwardPlusLightingFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_plus_lighting"
    }

    fn name(&self) -> &str {
        "Forward Plus Lighting"
    }

    fn description(&self) -> &str {
        "Builds clustered light lists for the forward lit pass"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("light_buffer".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer("forward_plus_params".into()),
            PipelineSlot::Buffer("forward_plus_clusters".into()),
            PipelineSlot::Buffer("forward_plus_light_indices".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let viewport_width = graph.viewport_width();
        let viewport_height = graph.viewport_height();
        let tile_count_x = div_ceil(viewport_width, self.config.tile_size).max(1);
        let tile_count_y = div_ceil(viewport_height, self.config.tile_size).max(1);
        let cluster_count = tile_count_x
            .saturating_mul(tile_count_y)
            .saturating_mul(self.config.cluster_count_z)
            .max(1);
        let params = ForwardPlusParamsGpu {
            tile_size: self.config.tile_size,
            tile_count_x,
            tile_count_y,
            cluster_count_z: self.config.cluster_count_z,
            max_lights_per_cluster: self.config.max_lights_per_cluster,
            light_count: MAX_LIGHTS_3D as u32,
            viewport_width,
            viewport_height,
            near_plane: 0.1,
            far_plane: 1000.0,
            _pad0: 0,
            _pad1: 0,
        };
        let clusters_size = u64::from(cluster_count)
            .saturating_mul(std::mem::size_of::<ForwardPlusClusterGpu>() as u64);
        let indices_size = u64::from(cluster_count)
            .saturating_mul(u64::from(self.config.max_lights_per_cluster))
            .saturating_mul(std::mem::size_of::<u32>() as u64);
        let shader_package = world
            .get_resource::<acacia_shader::ShaderVariantCache>()
            .and_then(|cache| {
                crate::shader_package::fixed(cache.library(), "forward_plus_cluster").ok()
            });

        graph.add_compute_pass("forward_plus_lighting", |b| {
            b.write_buffer(
                "forward_plus_params",
                acacia_gpu::api::BufferUsages::STORAGE | acacia_gpu::api::BufferUsages::COPY_DST,
                std::mem::size_of::<ForwardPlusParamsGpu>() as u64,
            );
            b.write_buffer(
                "forward_plus_clusters",
                acacia_gpu::api::BufferUsages::STORAGE,
                clusters_size.max(std::mem::size_of::<ForwardPlusClusterGpu>() as u64),
            );
            b.write_buffer(
                "forward_plus_light_indices",
                acacia_gpu::api::BufferUsages::STORAGE,
                indices_size.max(std::mem::size_of::<u32>() as u64),
            );
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("forward_plus_lighting: CameraUniformBuffer missing");
                    return;
                };
                let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
                    tracing::warn!("forward_plus_lighting: LightBuffer3D missing");
                    return;
                };

                let Some(&params_id) = res.resource_names.get("forward_plus_params") else {
                    return;
                };
                let Some(&clusters_id) = res.resource_names.get("forward_plus_clusters") else {
                    return;
                };
                let Some(&indices_id) = res.resource_names.get("forward_plus_light_indices") else {
                    return;
                };
                let Some(params_handle) = res.allocations.buffer_handle(params_id) else {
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
                let Ok(light_layout) = res.bind_groups.get_layout(light_buffer.bind_group_layout)
                else {
                    return;
                };
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    return;
                };
                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    return;
                };
                let Ok(params_buffer) = res.buffers.get(params_handle) else {
                    return;
                };
                let Ok(clusters_buffer) = res.buffers.get(clusters_handle) else {
                    return;
                };
                let Ok(indices_buffer) = res.buffers.get(indices_handle) else {
                    return;
                };
                ctx.write_buffer(params_buffer, 0, bytemuck::bytes_of(&params));
                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("forward_plus_lighting: baked shader package missing");
                    return;
                };

                let device = res.gpu;
                let Ok(cluster_layout) =
                    device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                        label: Some("forward_plus_cluster_compute"),
                        entries: &[
                            storage_entry(0, true),
                            storage_entry(1, false),
                            storage_entry(2, false),
                        ],
                    })
                else {
                    tracing::warn!("forward_plus_lighting: cluster layout creation failed");
                    return;
                };
                let Ok(cluster_bg) =
                    device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        label: Some("forward_plus_cluster_compute"),
                        layout: &cluster_layout,
                        entries: &[
                            buffer_entry(0, params_buffer),
                            buffer_entry(1, clusters_buffer),
                            buffer_entry(2, indices_buffer),
                        ],
                    })
                else {
                    tracing::warn!("forward_plus_lighting: cluster bind group creation failed");
                    return;
                };
                let Ok(pipeline_layout) =
                    device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                        label: Some("forward_plus_cluster_pipeline_layout"),
                        bind_group_layouts: &[
                            Some(camera_layout),
                            Some(light_layout),
                            Some(&cluster_layout),
                        ],
                        immediate_size: 0,
                    })
                else {
                    tracing::warn!("forward_plus_lighting: pipeline layout creation failed");
                    return;
                };
                let Ok(shader) =
                    device.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                        label: Some("forward_plus_cluster"),
                        package: shader_package,
                    })
                else {
                    tracing::warn!("forward_plus_lighting: shader package creation failed");
                    return;
                };
                let Ok(pipeline) =
                    device.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
                        label: Some("forward_plus_cluster"),
                        layout: Some(&pipeline_layout),
                        module: &shader,
                        entry_point: Some("cs_main"),
                        compilation_options: Default::default(),
                        cache: None,
                    })
                else {
                    tracing::warn!("forward_plus_lighting: compute pipeline creation failed");
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(2, &cluster_bg, &[]);
                pass.dispatch_workgroups(div_ceil(cluster_count, WORKGROUP_SIZE), 1, 1);
            });
        });
    }
}

fn sanitize_config(config: ForwardPlusConfig) -> ForwardPlusConfig {
    ForwardPlusConfig {
        tile_size: config.tile_size.max(1),
        cluster_count_z: config.cluster_count_z.max(1),
        max_lights_per_cluster: config.max_lights_per_cluster.max(1),
    }
}

fn div_ceil(value: u32, divisor: u32) -> u32 {
    value.saturating_add(divisor.saturating_sub(1)) / divisor.max(1)
}

fn storage_entry(binding: u32, read_only: bool) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
        ty: acacia_gpu::api::BindingType::Buffer {
            ty: acacia_gpu::api::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn buffer_entry(
    binding: u32,
    buffer: &acacia_gpu::api::Buffer,
) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

const _: () = assert!(std::mem::size_of::<ForwardPlusParamsGpu>() == 48);
const _: () = assert!(std::mem::size_of::<ForwardPlusClusterGpu>() == 16);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_is_sanitized() {
        let feature = ForwardPlusLightingFeature::with_config(ForwardPlusConfig {
            tile_size: 0,
            cluster_count_z: 0,
            max_lights_per_cluster: 0,
        });
        assert_eq!(feature.config().tile_size, 1);
        assert_eq!(feature.config().cluster_count_z, 1);
        assert_eq!(feature.config().max_lights_per_cluster, 1);
    }

    #[test]
    fn feature_metadata() {
        let feature = ForwardPlusLightingFeature::new();
        assert_eq!(feature.id(), "acacia::forward_plus_lighting");
        assert_eq!(
            feature.requires(),
            vec![PipelineSlot::Buffer("light_buffer".into())]
        );
        assert!(feature
            .produces()
            .contains(&PipelineSlot::Buffer("forward_plus_clusters".into())));
    }

    #[test]
    fn build_creates_cluster_buffers() {
        let feature = ForwardPlusLightingFeature::with_config(ForwardPlusConfig {
            tile_size: 16,
            cluster_count_z: 8,
            max_lights_per_cluster: 32,
        });
        let mut graph = RenderGraph::new(64, 64);
        let world = World::new();
        feature.build(&mut graph, &world);

        assert!(graph.try_set_output("forward_plus_params").is_ok());
        assert!(graph.try_set_output("forward_plus_clusters").is_ok());
        assert!(graph.try_set_output("forward_plus_light_indices").is_ok());
    }

    #[test]
    fn opaque_pass_keeps_forward_plus_pass_live_when_available() {
        let feature = ForwardPlusLightingFeature::new();
        let mut graph = RenderGraph::new(64, 64);
        let world = World::new();
        feature.build(&mut graph, &world);
        crate::features::OpaqueUnlitFeature.build(&mut graph, &world);
        acacia_post::TonemapFeature::new().build(&mut graph, &world);
        graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        acacia_post::CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("forward plus graph should compile");
        let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names,
            vec![
                "forward_plus_lighting",
                "unlit_forward",
                "tonemap",
                "composite"
            ]
        );
    }

    #[test]
    #[cfg(feature = "shader-authoring")]
    fn cluster_shader_preprocesses() {
        let source = crate::shader_registry::compose(
            &crate::shader_registry::FORWARD_PLUS_CLUSTER,
            &std::collections::BTreeSet::new(),
        );
        assert!(source.contains("fn cs_main"));
        assert!(source.contains("ForwardPlusCluster"));
    }
}
