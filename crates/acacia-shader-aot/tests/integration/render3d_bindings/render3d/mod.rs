use std::sync::Arc;

use acacia_gpu::{api, BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_material::{
    init_gpu_pipeline_resources, GpuPipelineConfig, GpuPipelineInit, LightingSources,
    LightingVariant,
};
use acacia_render::RenderTargetSettings;
use acacia_shader_aot::{build_shader_library, ShaderBackend};

mod clusters;
mod culling;
pub(super) mod deferred;
mod frame;
mod geometry;
pub(super) mod scene;
pub(super) mod shading;
pub mod sky;
pub mod water;

pub fn portable_gpu() -> Option<GpuDevice> {
    // Retain one device across tests so concurrent teardown cannot race
    // object creation in the graphics loader.
    static GPU: acacia_gpu_test_support::GpuTestHarness =
        acacia_gpu_test_support::GpuTestHarness::new();
    GPU.get_or_probe(|| {
        GpuDevice::new_with_backend_factory(
            None,
            &acacia_gpu_test_support::gpu_test_graphics_config(),
            "portable-wgpu",
            Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
        )
    })
}

pub struct Fixture {
    pub gpu: GpuDevice,
    pub buffers: BufferStore,
    pub textures: TextureStore,
    pub groups: BindGroupStore,
    pub samplers: SamplerCache,
    pub init: GpuPipelineInit,
    pub vertices: acacia_gpu::BufferHandle,
    pub indices: acacia_gpu::BufferHandle,
    pub shaders: Arc<acacia_shader::ShaderLibrary>,
    /// The lights variant of the lighting group over the fixture's lights.
    pub lights: api::BindGroup,
}

impl Fixture {
    pub fn new(gpu: &GpuDevice) -> Self {
        let backend = match gpu.backend().id {
            acacia_gpu::BackendId::WGPU => ShaderBackend::Wgpu,
            acacia_gpu::BackendId::METAL => ShaderBackend::Metal,
            acacia_gpu::BackendId::VULKAN => ShaderBackend::Ash,
            backend => panic!("unsupported renderer backend: {backend:?}"),
        };
        let shaders = build_shader_library(
            &[
                (
                    "acacia-material",
                    acacia_material::shader_registry::SHADER_VARIANT_SETS,
                ),
                (
                    "acacia-light3d",
                    acacia_light3d::shader_registry::VARIANT_SETS,
                ),
                (
                    "acacia-render3d",
                    acacia_render3d::shader_registry::VARIANT_SETS,
                ),
                (
                    "acacia-render",
                    acacia_render::shader_registry::VARIANT_SETS,
                ),
                (
                    "acacia-post",
                    acacia_post::shader_registry::SHARED_VARIANT_SETS,
                ),
                (
                    "acacia-post/post3d",
                    acacia_post::shader_registry::POST3D_VARIANT_SETS,
                ),
                ("acacia-line", acacia_line::shader_registry::VARIANT_SETS),
            ],
            &[backend],
        )
        .expect("bake all production material shader variants");
        let mut buffers = BufferStore::new();
        let mut textures = TextureStore::new();
        let mut groups = BindGroupStore::new();
        let mut samplers = SamplerCache::new();
        let mut init = init_gpu_pipeline_resources(
            gpu,
            &shaders,
            &mut buffers,
            &mut textures,
            &mut groups,
            &mut samplers,
            GpuPipelineConfig {
                shadow: &Default::default(),
                target: &RenderTargetSettings {
                    hdr_format: api::TextureFormat::Rgba8Unorm,
                    ..Default::default()
                },
            },
        )
        .expect("initialize every production material pipeline within the device limits");
        let identity = glam::Mat4::IDENTITY.to_cols_array_2d();
        let mut uploads = acacia_gpu::FrameUploadBatch::new();
        init.camera_ub.queue_upload(
            &mut uploads,
            &buffers,
            &acacia_material::CameraUniforms {
                view: identity,
                proj: identity,
                view_proj: identity,
                inv_view_proj: identity,
                camera_position: [0.0, 0.0, 2.0],
                near: 0.1,
                far: 100.0,
                frame_index: 0,
                _pad_before_vec3: [0.0; 2],
                _padding: [0.0; 3],
                pre_exposure: 1.0,
                unjittered_view_proj: identity,
                prev_view_proj: identity,
                jitter: [0.0; 2],
                prev_jitter: [0.0; 2],
            },
        );
        init.light_buffer.upload_lights(&mut uploads, &buffers, &[]);
        uploads.submit(gpu).unwrap();
        let vertices = [[-0.8, -0.8, 0.5], [0.8, -0.8, 0.5], [0.0, 0.8, 0.5]].map(|position| {
            acacia_mesh::SurfaceVertex {
                position,
                normal: [0.0, 0.0, 1.0],
                uv: [0.5, 0.5],
                color: [1.0; 4],
                tangent: [1.0, 0.0, 0.0, 1.0],
            }
        });
        let vertices = buffers.create_init(
            gpu,
            "compact_geometry_vertices",
            bytemuck::cast_slice(&vertices),
            api::BufferUsages::VERTEX,
        );
        let indices = buffers.create_init(
            gpu,
            "compact_geometry_indices",
            bytemuck::cast_slice(&[0u32, 1, 2]),
            api::BufferUsages::INDEX,
        );
        let lights = init
            .lighting_group
            .create_bind_group(
                gpu,
                &groups,
                LightingVariant::Lights,
                &LightingSources {
                    lights: buffers.get(init.light_buffer.buffer).unwrap(),
                    clusters: None,
                    shadows: Default::default(),
                    environment: None,
                    occlusion: None,
                    atmosphere_transmittance: Default::default(),
                    contact_mask: None,
                },
            )
            .unwrap();
        Self {
            gpu: gpu.clone(),
            buffers,
            textures,
            groups,
            samplers,
            init,
            vertices,
            indices,
            shaders: Arc::new(shaders),
            lights,
        }
    }

    /// The fixture's lights, with no clusters, shadow maps, environment or
    /// ambient occlusion.
    pub fn light_sources(&self) -> LightingSources<'_> {
        LightingSources {
            lights: self.buffers.get(self.init.light_buffer.buffer).unwrap(),
            clusters: None,
            shadows: Default::default(),
            environment: None,
            occlusion: None,
            atmosphere_transmittance: Default::default(),
            contact_mask: None,
        }
    }

    /// The lighting group of `variant` binding `sources`.
    pub fn lighting(
        &self,
        variant: LightingVariant,
        sources: &LightingSources<'_>,
    ) -> api::BindGroup {
        self.init
            .lighting_group
            .create_bind_group(&self.gpu, &self.groups, variant, sources)
            .unwrap()
    }
}

pub fn qualify(gpu: &GpuDevice) {
    let mut fixture = Fixture::new(gpu);
    frame::camera_clear_reaches_the_frame_target(&fixture);
    geometry::growth_rebinds_draws_and_retains_encoded_resources(&mut fixture);
    scene::clustered_lit_and_transmission_use_the_scene_group(&mut fixture);
    deferred::optional_lighting_groups_render(&fixture);
    sky::cubemap_sky_turns_with_its_rotation(&fixture);
    sky::sky_is_drawn_in_pre_exposed_luminance(&fixture);
    sky::rays::cubemap_sky_follows_each_pixel_ray(&fixture);
    culling::culled_instances_draw_through_the_compact_group(fixture);
}
