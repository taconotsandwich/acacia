use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render3d::skybox::Skybox;
use acacia_shader::{ShaderError, ShaderLibrary};

use crate::camera_uniforms::CameraUniformBuffer;

/// Cubemap skybox rendered at the far plane as a fullscreen triangle.
pub struct SkyboxFeature;

impl RenderFeature for SkyboxFeature {
    fn id(&self) -> &'static str {
        "acacia::skybox"
    }

    fn name(&self) -> &str {
        "Skybox"
    }

    fn description(&self) -> &str {
        "Cubemap skybox rendered at the far plane"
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
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;

        graph.add_pass("skybox", |b| {
            // Read depth for depth testing (renders at depth=1.0, LessEqual).
            // This also creates a dependency edge to the opaque pass that
            // wrote depth, keeping it alive in dead pass elimination.
            b.read_depth("depth");
            // Write to hdr with LoadOp::Load to preserve opaque geometry.
            b.write_color("hdr", hdr_format);
            b.set_execute_with_world(|ctx, world, res| {
                let Some(skybox) = world.get_resource::<Skybox>() else {
                    return;
                };
                if !skybox.enabled {
                    return;
                }

                let Some(camera_output) = world.get_resource::<CurrentRenderCameraOutput>() else {
                    return;
                };
                if !camera_output.draws_skybox {
                    return;
                }

                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    return;
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    return;
                };

                let Some(skybox_res) = world.get_resource::<SkyboxPipelineRes>() else {
                    return;
                };

                let pass = ctx.pass();
                pass.set_pipeline(&skybox_res.pipeline);
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, &skybox_res.bind_group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

/// Depth state for the skybox pipeline. The shader emits clip depth 1.0
/// (the far plane), so LessEqual passes only where no geometry wrote a
/// closer depth; Always here would paint the sky over the whole frame.
fn skybox_depth_stencil(
    depth_format: acacia_gpu::api::TextureFormat,
) -> acacia_gpu::api::DepthStencilState {
    acacia_gpu::api::DepthStencilState {
        format: depth_format,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_gpu::api::CompareFunction::LessEqual),
        stencil: acacia_gpu::api::StencilState::default(),
        bias: acacia_gpu::api::DepthBiasState::default(),
    }
}

fn skybox_multisample_state(
    target_settings: &RenderTargetSettings,
) -> acacia_gpu::api::MultisampleState {
    acacia_gpu::api::MultisampleState {
        count: target_settings.sample_count(),
        ..Default::default()
    }
}

/// ECS resource holding the GPU pipeline and bind group for the skybox pass.
///
/// Created at initialization time when the GPU device is available and a
/// cubemap texture has been loaded. The skybox render feature checks for
/// this resource's existence and skips rendering if it is absent.
pub struct SkyboxPipelineRes {
    pub pipeline: acacia_gpu::api::RenderPipeline,
    pub bind_group: acacia_gpu::api::BindGroup,
    pub bg_layout: acacia_gpu::api::BindGroupLayout,
    pub params_buffer: acacia_gpu::api::Buffer,
}

impl Resource for SkyboxPipelineRes {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for SkyboxPipelineRes {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for SkyboxPipelineRes {}

/// GPU-side uniform for skybox parameters. Must match the WGSL `SkyboxParams` struct.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkyboxParams {
    pub intensity: f32,
    pub _pad0: f32,
    pub _pad1: f32,
    pub _pad2: f32,
}

impl SkyboxPipelineRes {
    /// Create the skybox rendering pipeline and bind group.
    ///
    /// `camera_bg_layout_ref` is the shared camera uniform bind group layout (group 0).
    /// `cubemap_view` is a `TextureViewDimension::Cube` view of the cubemap texture.
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        camera_bg_layout_ref: &acacia_gpu::api::BindGroupLayout,
        cubemap_view: &acacia_gpu::api::TextureView,
        intensity: f32,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let hdr_format = target_settings.hdr_format;
        let depth_format = target_settings.depth_format;
        let bg_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("skybox"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: true,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::Cube,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Sampler(
                            acacia_gpu::api::SamplerBindingType::Filtering,
                        ),
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                        ty: acacia_gpu::api::BindingType::Buffer {
                            ty: acacia_gpu::api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            })?;

        let params = SkyboxParams {
            intensity,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        };
        let params_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("skybox_params"),
            contents: bytemuck::bytes_of(&params),
            usage: acacia_gpu::api::BufferUsages::UNIFORM,
        })?;

        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("skybox_sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Linear,
            min_filter: acacia_gpu::api::FilterMode::Linear,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Linear,
            ..Default::default()
        })?;

        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("skybox_bg"),
            layout: &bg_layout,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(cubemap_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        })?;

        let shader_package = crate::shader_package::fixed(shaders, "skybox")?;
        let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("skybox_shader"),
            package: &shader_package,
        })?;

        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("skybox_pipeline"),
                bind_group_layouts: &[Some(camera_bg_layout_ref), Some(&bg_layout)],
                immediate_size: 0,
            })?;

        let pipeline = gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some("skybox_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: acacia_gpu::api::VertexState {
                module: &shader_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: &shader_module,
                entry_point: Some("fs_main"),
                targets: &[Some(acacia_gpu::api::ColorTargetState {
                    format: hdr_format,
                    blend: None,
                    write_mask: acacia_gpu::api::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: acacia_gpu::api::PrimitiveState {
                topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(skybox_depth_stencil(depth_format)),
            multisample: skybox_multisample_state(target_settings),
            multiview_mask: None,
            cache: None,
        })?;

        Ok(Self {
            pipeline,
            bind_group,
            bg_layout,
            params_buffer,
        })
    }

    /// Update the intensity parameter on the GPU.
    pub fn update_intensity(
        &self,
        gpu: &GpuDevice,
        intensity: f32,
    ) -> Result<(), acacia_gpu::GpuError> {
        let params = SkyboxParams {
            intensity,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        };
        gpu.write_buffer(&self.params_buffer, 0, bytemuck::bytes_of(&params))?;
        Ok(())
    }
}

// Compile-time size assertion for SkyboxParams (must be 16 bytes / vec4 aligned)
const _: () = assert!(std::mem::size_of::<SkyboxParams>() == 16);

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;

    #[test]
    fn skybox_feature_requires_hdr_and_depth() {
        let feature = SkyboxFeature;
        let requires = feature.requires();
        assert!(requires.contains(&PipelineSlot::Color("hdr".into())));
        assert!(requires.contains(&PipelineSlot::Depth("depth".into())));
    }

    #[test]
    fn skybox_feature_produces_hdr() {
        let feature = SkyboxFeature;
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
    }

    #[test]
    fn skybox_feature_id_and_name() {
        let feature = SkyboxFeature;
        assert_eq!(feature.id(), "acacia::skybox");
        assert_eq!(feature.name(), "Skybox");
    }

    #[test]
    fn pipeline_validates_with_skybox() {
        let mut pipeline = acacia_render::RenderPipeline::new();
        pipeline.add_feature(Box::new(crate::pbr_features::GBufferFeature));
        pipeline.add_feature(Box::new(crate::pbr_features::DeferredLightingFeature));
        pipeline.add_feature(Box::new(crate::features::OpaqueUnlitFeature));
        pipeline.add_feature(Box::new(SkyboxFeature));
        pipeline.add_feature(Box::new(acacia_post::TonemapFeature::new()));
        pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn frame_graph_compiles_with_skybox() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        crate::features::OpaqueUnlitFeature.build(&mut graph, &world);
        SkyboxFeature.build(&mut graph, &world);
        acacia_post::TonemapFeature::new().build(&mut graph, &world);

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        acacia_post::CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile with skybox");
        let names = compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names,
            vec!["unlit_forward", "skybox", "tonemap", "composite"]
        );
    }

    #[test]
    fn skybox_depth_test_keeps_geometry_in_front() {
        let state = skybox_depth_stencil(acacia_gpu::api::TextureFormat::Depth32Float);
        assert_eq!(
            state.depth_compare,
            Some(acacia_gpu::api::CompareFunction::LessEqual)
        );
        assert_eq!(state.depth_write_enabled, Some(false));
    }

    #[test]
    fn skybox_params_layout() {
        assert_eq!(std::mem::size_of::<SkyboxParams>(), 16);
        assert_eq!(std::mem::align_of::<SkyboxParams>(), 4);
    }

    #[test]
    fn skybox_pipeline_uses_supported_sample_count() {
        let settings = RenderTargetSettings {
            sample_count: 4,
            ..Default::default()
        };
        assert_eq!(skybox_multisample_state(&settings).count, 4);
    }
}
