use std::sync::Arc;

use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore, api};
use acacia_material::{
    GpuPipelineConfig, GpuPipelineInit, LightingSources, LightingVariant, init_gpu_pipeline_resources,
};
use acacia_render::RenderTargetSettings;
use acacia_shader_groups::ShaderRegistry;

fn shader_registry() -> ShaderRegistry {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_post_shader_aot::register(&mut registry);
    acacia_rendering3d_shader_aot::register(&mut registry);
    registry
}

/// A device without `INDIRECT_FIRST_INSTANCE`, as on WebGPU without the
/// feature: natively, or through wgpu when `portable`.
pub fn gpu_without_first_instance(portable: bool) -> Option<GpuDevice> {
    static NATIVE: acacia_gpu_test_support::GpuTestHarness = acacia_gpu_test_support::GpuTestHarness::new();
    static PORTABLE: acacia_gpu_test_support::GpuTestHarness = acacia_gpu_test_support::GpuTestHarness::new();
    let mut config = acacia_gpu_test_support::gpu_test_graphics_config();
    config
        .requirements
        .optional_features
        .remove(acacia_rhi::GraphicsFeatures::INDIRECT_FIRST_INSTANCE);
    let gpu = if portable {
        PORTABLE.get_or_probe(|| {
            GpuDevice::new_with_backend_factory(
                None,
                &config,
                "portable-wgpu",
                Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
            )
        })
    } else {
        NATIVE.get_or_probe(|| GpuDevice::new_with_config(&config))
    }?;
    assert!(
        !acacia_render3d::supports_indirect_first_instance(&gpu),
        "the device draws without a first instance"
    );
    Some(gpu)
}

pub(crate) fn shader_library(gpu: &GpuDevice) -> Arc<acacia_shader::ShaderLibrary> {
    let registry = shader_registry();
    acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu))
}

pub struct Fixture {
    pub gpu: GpuDevice,
    pub buffers: BufferStore,
    pub textures: TextureStore,
    pub groups: BindGroupStore,
    pub samplers: SamplerCache,
    pub init: GpuPipelineInit,
    pub vertices: acacia_gpu::GpuBufferId,
    pub indices: acacia_gpu::GpuBufferId,
    pub shaders: Arc<acacia_shader::ShaderLibrary>,
}

impl Fixture {
    pub fn new(gpu: &GpuDevice) -> Self {
        let shaders = shader_library(gpu);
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
                    hdr_format: acacia_rhi::TextureFormat::Rgba8Unorm,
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
        init.camera_ub.submit_uploads(gpu, &buffers, &mut uploads).unwrap();
        let vertices =
            [[-0.8, -0.8, 0.5], [0.8, -0.8, 0.5], [0.0, 0.8, 0.5]].map(|position| acacia_mesh::SurfaceVertex {
                position,
                normal: [0.0, 0.0, 1.0],
                uv: [0.5, 0.5],
                color: [1.0; 4],
                tangent: [1.0, 0.0, 0.0, 1.0],
                lightmap_uv: [0.0; 2],
            });
        let vertices = buffers.create_init(
            gpu,
            "compact_geometry_vertices",
            bytemuck::cast_slice(&vertices),
            acacia_rhi::BufferUsages::VERTEX,
        );
        let indices = buffers.create_init(
            gpu,
            "compact_geometry_indices",
            bytemuck::cast_slice(&[0u32, 1, 2]),
            acacia_rhi::BufferUsages::INDEX,
        );
        Self {
            gpu: gpu.clone(),
            buffers,
            textures,
            groups,
            samplers,
            init,
            vertices,
            indices,
            shaders,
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
            diffusion_profiles: None,
            contact_mask: None,
            screen_reflections: None,
            probe_volumes: None,
            cloud_shadow: None,
            cookie_atlas: None,
            cookie_table: None,
        }
    }

    /// The lighting group of `variant` binding `sources`.
    pub fn lighting(&self, variant: LightingVariant, sources: &LightingSources<'_>) -> api::BindGroup {
        self.init
            .lighting_group
            .create_bind_group(&self.gpu, &self.groups, variant, sources)
            .unwrap()
    }
}
