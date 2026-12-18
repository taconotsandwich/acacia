use std::sync::Arc;

use acacia_ecs::{Resource, World};
use acacia_gpu::GpuDevice;
use acacia_render::RenderPassEvent;
use acacia_render::RenderTargetSettings;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::graph::RenderGraph;
use acacia_render3d::skybox::Skybox;
use acacia_render3d::{EnvironmentPasses, SkyEnvironmentUpdate};
use acacia_shader::{ShaderError, ShaderLibrary};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::retarget::PipelineTarget;

pub use acacia_render3d::CloudQuality;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcaciaSkyFeature {
    pub aerial_slices: u32,
    pub environment_update: SkyEnvironmentUpdate,
    pub clouds_quality: CloudQuality,
}

impl Default for AcaciaSkyFeature {
    fn default() -> Self {
        Self {
            aerial_slices: 32,
            environment_update: SkyEnvironmentUpdate::OnChange,
            clouds_quality: CloudQuality::Reference,
        }
    }
}

/// Error parsing authored settings for [`AcaciaSkyFeature`].
#[derive(Debug, Clone, PartialEq)]
pub enum SkyFeatureSettingsError {
    UnknownSetting(String),
    Setting(acacia_render::RenderSettingError),
    InvalidEnvironmentUpdate(&'static str),
    InvalidCloudQuality(&'static str),
}

impl std::fmt::Display for SkyFeatureSettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownSetting(key) => write!(f, "unknown sky setting '{key}'"),
            Self::Setting(error) => error.fmt(f),
            Self::InvalidEnvironmentUpdate(message) | Self::InvalidCloudQuality(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SkyFeatureSettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Setting(error) => Some(error),
            _ => None,
        }
    }
}

impl From<acacia_render::RenderSettingError> for SkyFeatureSettingsError {
    fn from(error: acacia_render::RenderSettingError) -> Self {
        Self::Setting(error)
    }
}

impl AcaciaSkyFeature {
    pub fn from_settings(settings: &acacia_binary::Table) -> Result<Self, SkyFeatureSettingsError> {
        use acacia_render::config::settings::{setting_u32, setting_u32_in_range};

        for key in settings.keys() {
            if !["aerial_slices", "environment_update", "clouds_quality"].contains(&key.as_str()) {
                return Err(SkyFeatureSettingsError::UnknownSetting(key.clone()));
            }
        }
        Ok(Self {
            aerial_slices: setting_u32_in_range(settings, "aerial_slices", 32, 1, 128)?,
            environment_update: SkyEnvironmentUpdate::try_from(setting_u32(settings, "environment_update", 0)?)
                .map_err(SkyFeatureSettingsError::InvalidEnvironmentUpdate)?,
            clouds_quality: CloudQuality::try_from(setting_u32(settings, "clouds_quality", 0)?)
                .map_err(SkyFeatureSettingsError::InvalidCloudQuality)?,
        })
    }
}

impl AcaciaRenderFeature for AcaciaSkyFeature {
    fn id(&self) -> &'static str {
        "acacia::sky"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Skybox)
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "Sky"
    }

    fn description(&self) -> &str {
        "The scene's sky behind its geometry: its atmosphere or a cubemap"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    /// The environment's shared work (the atmosphere's lookup tables and
    /// the capture of the environment the scene is lit by) runs in the
    /// frame graph of every pipeline that draws a sky.
    fn build_frame(&self, graph: &mut RenderGraph, world: &World) {
        let passes = world
            .get_resource::<EnvironmentPasses>()
            .map(|passes| Arc::clone(&passes.0));
        if let Some(passes) = passes {
            passes.build_frame(graph, world, self.environment_update);
        }
    }

    fn warm(
        &self,
        world: &World,
        _path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        acacia_post::atmosphere_apply::warm_atmosphere_apply(world)
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let draws_sky = world.get_resource::<CurrentRenderCameraOutput>().is_some_and(|output| {
            output.draws_sky
                && output
                    .environment_effects
                    .contains(acacia_render::EnvironmentEffects::SKY)
        });
        let passes = world
            .get_resource::<EnvironmentPasses>()
            .map(|passes| Arc::clone(&passes.0));
        if let Some(passes) = &passes {
            passes.build_clouds(graph, world, self.clouds_quality);
        }
        if draws_sky {
            let physical = passes.as_ref().is_some_and(|passes| {
                passes.build_view(graph, world);
                passes.build_sky(graph, world)
            });
            if !physical {
                Self::build_cubemap(graph, world);
            }
        }
        if let Some(passes) = passes {
            passes.composite_clouds(graph, world);
            passes.build_aerial(graph, world, self.aerial_slices);
        }
        if !graph.schedules_feature("acacia::scene_color_copy") {
            acacia_post::build_atmosphere_apply(graph, world);
        }
    }
}

impl AcaciaSkyFeature {
    fn build_cubemap(graph: &mut RenderGraph, world: &World) {
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;

        let scene = graph.scene_color().to_owned();
        graph.add_pass("sky", |b| {
            // Read depth for depth testing (renders at depth=1.0, LessEqual).
            // This also creates a dependency edge to the opaque pass that
            // wrote depth, keeping it alive in dead pass elimination.
            b.read_depth("depth");
            // Write to hdr with LoadOp::Load to preserve opaque geometry.
            b.write_color(&scene, hdr_format);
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
                if !camera_output.draws_sky {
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
fn skybox_depth_stencil(depth_format: acacia_rhi::TextureFormat) -> acacia_rhi::DepthStencilState {
    acacia_rhi::DepthStencilState {
        format: depth_format,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_core::CompareFunction::LessEqual),
        stencil: acacia_rhi::StencilState::default(),
        bias: acacia_rhi::DepthBiasState::default(),
    }
}

fn skybox_multisample_state(target_settings: &RenderTargetSettings) -> acacia_rhi::MultisampleState {
    acacia_rhi::MultisampleState {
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
    /// The camera uniform bind group layout the pipeline reads group 0 by.
    pub camera_bg_layout: acacia_gpu::api::BindGroupLayout,
    /// The targets the pipeline is built for.
    pub target: PipelineTarget,
}

impl Resource for SkyboxPipelineRes {}

/// GPU-side uniform for skybox parameters. Must match the WGSL `SkyboxParams` struct.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkyboxParams {
    pub intensity: f32,
    pub rotation_sin: f32,
    pub rotation_cos: f32,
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
        rotation: f32,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let bg_layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Texture {
                        sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                        view_dimension: acacia_rhi::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                    count: None,
                },
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: acacia_rhi::ShaderStages::FRAGMENT,
                    ty: acacia_rhi::BindingType::Buffer {
                        ty: acacia_rhi::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ])
            .with_label("skybox"),
        )?;

        let (rotation_sin, rotation_cos) = rotation.rem_euclid(360.0).to_radians().sin_cos();
        let params = SkyboxParams {
            intensity,
            rotation_sin,
            rotation_cos,
            _pad2: 0.0,
        };
        let params_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("skybox_params"),
            contents: bytemuck::bytes_of(&params),
            usage: acacia_rhi::BufferUsages::UNIFORM | acacia_rhi::BufferUsages::COPY_DST,
        })?;

        let sampler = gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
            label: Some("skybox_sampler".into()),
            mag_filter: acacia_core::FilterMode::Linear,
            min_filter: acacia_core::FilterMode::Linear,
            mipmap_filter: acacia_core::FilterMode::Linear,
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

        Ok(Self {
            pipeline: skybox_pipeline(gpu, shaders, camera_bg_layout_ref, &bg_layout, target_settings)?,
            bind_group,
            bg_layout,
            params_buffer,
            camera_bg_layout: camera_bg_layout_ref.clone(),
            target: PipelineTarget::of(target_settings),
        })
    }

    /// This skybox's pipeline rebuilt for the targets of `target_settings`.
    /// It keeps its bind group layouts, so its bind group and the camera's
    /// stay valid.
    pub fn retargeted(
        self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target_settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let Self {
            pipeline,
            bind_group,
            bg_layout,
            params_buffer,
            camera_bg_layout,
            target: _,
        } = self;
        // The stale pipeline goes before its replacement is built.
        drop(pipeline);
        Ok(Self {
            pipeline: skybox_pipeline(gpu, shaders, &camera_bg_layout, &bg_layout, target_settings)?,
            bind_group,
            bg_layout,
            params_buffer,
            camera_bg_layout,
            target: PipelineTarget::of(target_settings),
        })
    }

    /// Update the luminance and rotation parameters on the GPU.
    pub fn update_parameters(
        &self,
        gpu: &GpuDevice,
        intensity: f32,
        rotation: f32,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (rotation_sin, rotation_cos) = rotation.rem_euclid(360.0).to_radians().sin_cos();
        let params = SkyboxParams {
            intensity,
            rotation_sin,
            rotation_cos,
            _pad2: 0.0,
        };
        gpu.write_buffer(&self.params_buffer, 0, bytemuck::bytes_of(&params))?;
        Ok(())
    }
}

/// The skybox pipeline reading the camera by `camera_bg_layout` and the
/// cubemap by `bg_layout`, drawing into the targets of `target_settings`.
fn skybox_pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    camera_bg_layout: &acacia_gpu::api::BindGroupLayout,
    bg_layout: &acacia_gpu::api::BindGroupLayout,
    target_settings: &RenderTargetSettings,
) -> Result<acacia_gpu::api::RenderPipeline, ShaderError> {
    let shader_package = crate::shader_package::fixed(shaders, "skybox")?;
    let shader_module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some("skybox_shader"),
        package: &shader_package,
    })?;

    let pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("skybox_pipeline"),
        bind_group_layouts: &[Some(camera_bg_layout), Some(bg_layout)],
        immediate_size: 0,
    })?;

    Ok(gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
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
            targets: &[Some(acacia_rhi::ColorTargetState {
                format: target_settings.hdr_format,
                blend: None,
                write_mask: acacia_rhi::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: acacia_rhi::PrimitiveState {
            topology: acacia_rhi::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: Some(skybox_depth_stencil(target_settings.depth_format)),
        multisample: skybox_multisample_state(target_settings),
        multiview_mask: None,
        cache: None,
    })?)
}

// Compile-time size assertion for SkyboxParams (must be 16 bytes / vec4 aligned)
const _: () = assert!(std::mem::size_of::<SkyboxParams>() == 16);

#[cfg(test)]
#[path = "tests/sky_feature/mod.rs"]
mod tests;
