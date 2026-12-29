//! Fullscreen pass pipelines and shared single/two-texture pass builders.

use acacia_core::FilterMode;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, FragmentState,
    PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor,
    Sampler, ShaderModule, ShaderModuleDescriptor, TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendState, BufferBindingType, BufferUsages,
    ColorTargetState, ColorWrites, MultisampleState, PrimitiveState, PrimitiveTopology, SamplerBindingType,
    SamplerDescriptor, ShaderStages, TextureFormat, TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};

use crate::uniforms::CompositeParamsGpu;

pub(crate) fn linear_sampler(gpu: &GpuDevice, label: &str) -> Result<Sampler, GpuError> {
    gpu.create_sampler(&SamplerDescriptor {
        label: Some(label.into()),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: FilterMode::Linear,
        ..Default::default()
    })
}

pub(crate) fn fragment_texture_entry(binding: u32, sample_type: TextureSampleType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn fragment_sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}

pub(crate) fn fragment_uniform_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(crate) fn texture_params_layout(gpu: &GpuDevice, label: &str) -> Result<BindGroupLayout, GpuError> {
    let filterable_color = TextureSampleType::Float { filterable: true };
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            fragment_texture_entry(0, filterable_color),
            fragment_sampler_entry(1),
            fragment_uniform_entry(2),
        ])
        .with_label(label),
    )
}

pub(crate) fn texture_params_bind_group(
    gpu: &GpuDevice,
    label: &str,
    layout: &BindGroupLayout,
    texture_view: &TextureView,
    sampler: &Sampler,
    params_buffer: &Buffer,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 2,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

pub(crate) fn two_texture_params_layout(
    gpu: &GpuDevice,
    label: &str,
    first: TextureSampleType,
    second: TextureSampleType,
) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            fragment_texture_entry(0, first),
            fragment_texture_entry(1, second),
            fragment_sampler_entry(2),
            fragment_uniform_entry(3),
        ])
        .with_label(label),
    )
}

pub(crate) fn two_texture_params_bind_group(
    gpu: &GpuDevice,
    label: &str,
    layout: &BindGroupLayout,
    first_view: &TextureView,
    second_view: &TextureView,
    sampler: &Sampler,
    params_buffer: &Buffer,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(first_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(second_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

pub(crate) struct FullscreenPipelineDesc<'a> {
    pub label: &'a str,
    pub layout: &'a PipelineLayout,
    pub module: &'a ShaderModule,
    pub fragment_entry: &'a str,
    pub target_format: TextureFormat,
    pub blend: Option<BlendState>,
    pub sample_count: u32,
}

pub(crate) fn create_fullscreen_pipeline(
    gpu: &GpuDevice,
    desc: FullscreenPipelineDesc<'_>,
) -> Result<RenderPipeline, GpuError> {
    let targets = [Some(ColorTargetState {
        format: desc.target_format,
        blend: desc.blend,
        write_mask: ColorWrites::ALL,
    })];
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(desc.label),
        layout: Some(desc.layout),
        vertex: VertexState {
            module: desc.module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: desc.module,
            entry_point: Some(desc.fragment_entry),
            targets: &targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState {
            count: desc.sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) struct SingleFullscreenPipelineDesc<'a> {
    pub label: &'a str,
    pub bind_group_layout: &'a BindGroupLayout,
    pub module: &'a ShaderModule,
    pub fragment_entry: &'a str,
    pub target_format: TextureFormat,
    pub blend: Option<BlendState>,
    pub sample_count: u32,
}

pub(crate) fn create_single_layout_fullscreen_pipeline(
    gpu: &GpuDevice,
    desc: SingleFullscreenPipelineDesc<'_>,
) -> Result<RenderPipeline, GpuError> {
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(desc.label),
        bind_group_layouts: &[Some(desc.bind_group_layout)],
        immediate_size: 0,
    })?;
    create_fullscreen_pipeline(
        gpu,
        FullscreenPipelineDesc {
            label: desc.label,
            layout: &pipeline_layout,
            module: desc.module,
            fragment_entry: desc.fragment_entry,
            target_format: desc.target_format,
            blend: desc.blend,
            sample_count: desc.sample_count,
        },
    )
}

/// ECS resource holding fullscreen pass pipelines (tonemap + composite).
pub struct FullscreenPipelineRes {
    pub tonemap_pipeline: RenderPipeline,
    pub tonemap_pipeline_bgra_srgb: RenderPipeline,
    pub tonemap_pipeline_rgba_unorm: RenderPipeline,
    pub tonemap_pipeline_bgra_unorm: RenderPipeline,
    pub tonemap_bg_layout: BindGroupLayout,
    pub composite_pipeline: RenderPipeline,
    pub composite_pipeline_bgra_srgb: RenderPipeline,
    pub composite_pipeline_rgba_unorm: RenderPipeline,
    pub composite_pipeline_bgra_unorm: RenderPipeline,
    pub composite_pipeline_rgba16_float: RenderPipeline,
    pub composite_bg_layout: BindGroupLayout,
    pub sampler: Sampler,
}

impl Resource for FullscreenPipelineRes {}

/// Build [`FullscreenPipelineRes`] from the world's GPU device and baked shader
/// library. Every composition that carries the `acacia-post` package calls this
/// once after the GPU and shader plugins are installed, so the shared post
/// effects reach their pipelines without a 3D render path in the graph.
///
/// It also registers the zone overrides of the post effects, once per world,
/// and inserts the world's [`crate::AntiAliasing`] option when it has none.
/// A world without a complete GPU context (headless tests) or with the
/// pipelines already present gets no pipelines.
pub fn install_fullscreen_pipelines(world: &mut World) {
    crate::zone::ZoneOverrides::register(world);
    if world.get_resource::<crate::AntiAliasing>().is_none() {
        world.insert_resource(crate::AntiAliasing::default());
    }
    #[cfg(feature = "post3d")]
    crate::AtmosphereApplyPipelines::install(world);
    if world
        .get_resource::<acacia_render::engine::RenderGraphCompositeBlitHook>()
        .is_none()
    {
        world.insert_resource(acacia_render::engine::RenderGraphCompositeBlitHook::new(
            std::sync::Arc::new(FullscreenCompositeBlitBackend {
                params: StreamedBuffer::new("composite_params", BufferUsages::UNIFORM),
            }),
        ));
    }
    if world.get_resource::<FullscreenPipelineRes>().is_some() {
        return;
    }
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        return;
    };
    let pipelines = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        FullscreenPipelineRes::new(&gpu, &shaders)
            .unwrap_or_else(|error| panic!("post GPU initialization rejected baked shader packages: {error}"))
    };
    world.insert_resource(pipelines);
}

struct FullscreenCompositeBlitBackend {
    params: StreamedBuffer,
}

impl acacia_render::engine::RenderGraphCompositeBlitBackend for FullscreenCompositeBlitBackend {
    fn try_blit(
        &self,
        ctx: &mut acacia_render::engine::RenderPassContext<'_>,
        world: &World,
        res: &acacia_render::engine::RenderResources<'_>,
        source: acacia_render::engine::VirtualResourceId,
        destination: acacia_render::engine::VirtualResourceId,
        native_output_rect: (u32, u32, u32, u32),
        output_upscale: acacia_render::engine::OutputUpscale,
    ) -> bool {
        let Some(fs_res) = world.get_resource::<FullscreenPipelineRes>() else {
            return false;
        };
        let Some(source_handle) = res.allocations.texture_handle(source) else {
            tracing::warn!("composite: source texture handle missing");
            return true;
        };
        let Ok(source_view) = res.textures.view(source_handle) else {
            tracing::warn!("composite: source texture view failed");
            return true;
        };
        let target_format = res
            .allocations
            .texture_handle(destination)
            .and_then(|handle| res.textures.format(handle).ok())
            .unwrap_or(TextureFormat::Rgba8UnormSrgb);
        let Some(pipeline) = fs_res.composite_pipeline_for(target_format) else {
            return false;
        };
        let (viewport_x, viewport_y, viewport_width, viewport_height) = native_output_rect;
        let source_size = res
            .textures
            .texture(source_handle)
            .map(|tex| (tex.width().max(1), tex.height().max(1)))
            .unwrap_or((viewport_width.max(1), viewport_height.max(1)));
        let upscale = output_upscale.shader_params(source_size, (viewport_width, viewport_height));
        let params = CompositeParamsGpu {
            source_uv: glam::Vec4::from_array(output_upscale.source_uv),
            upscale: glam::Vec4::from_array(upscale),
        }
        .encode();
        let Ok(params_buffer) = self
            .params
            .write(res.gpu, &params, |buffer, bytes| ctx.write_buffer(buffer, 0, bytes))
        else {
            tracing::warn!("composite: parameter buffer creation failed");
            return true;
        };
        let Ok(bind_group) = texture_params_bind_group(
            res.gpu,
            "composite_bg",
            &fs_res.composite_bg_layout,
            source_view,
            &fs_res.sampler,
            &params_buffer,
        ) else {
            tracing::warn!("composite: bind group creation failed");
            return true;
        };
        let pass = ctx.pass();
        pass.set_viewport(
            viewport_x as f32,
            viewport_y as f32,
            viewport_width as f32,
            viewport_height as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(viewport_x, viewport_y, viewport_width, viewport_height);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
        true
    }
}

impl FullscreenPipelineRes {
    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let sampler = linear_sampler(gpu, "fullscreen_sampler")?;
        let tonemap_bg_layout = texture_params_layout(gpu, "tonemap")?;

        let tonemap_package = crate::shader_package::library_fixed(shaders, "fullscreen_tonemap")?;
        let tonemap_shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("tonemap_shader"),
            package: &tonemap_package,
        })?;

        let tonemap_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("tonemap_pipeline"),
            bind_group_layouts: &[Some(&tonemap_bg_layout)],
            immediate_size: 0,
        })?;

        let make_tonemap = |format| {
            create_fullscreen_pipeline(
                gpu,
                FullscreenPipelineDesc {
                    label: "tonemap_pipeline",
                    layout: &tonemap_pipeline_layout,
                    module: &tonemap_shader,
                    fragment_entry: "fs_main",
                    target_format: format,
                    blend: None,
                    sample_count: 1,
                },
            )
        };
        let tonemap_pipeline = make_tonemap(TextureFormat::Rgba8UnormSrgb)?;
        let tonemap_pipeline_bgra_srgb = make_tonemap(TextureFormat::Bgra8UnormSrgb)?;
        let tonemap_pipeline_rgba_unorm = make_tonemap(TextureFormat::Rgba8Unorm)?;
        let tonemap_pipeline_bgra_unorm = make_tonemap(TextureFormat::Bgra8Unorm)?;

        let composite_bg_layout = texture_params_layout(gpu, "composite")?;

        let composite_package = crate::shader_package::library_fixed(shaders, "post_composite")?;
        let composite_shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("composite_shader"),
            package: &composite_package,
        })?;

        let encoded_package = shaders.package(&acacia_shader::VariantKey::new(
            "post_composite",
            ["TARGET_NEEDS_SRGB_ENCODE".to_string()].into(),
        ))?;
        let encoded_shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("composite_encoded_shader"),
            package: encoded_package,
        })?;

        let composite_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("composite_pipeline"),
            bind_group_layouts: &[Some(&composite_bg_layout)],
            immediate_size: 0,
        })?;

        let make_composite = |shader, format| {
            create_fullscreen_pipeline(
                gpu,
                FullscreenPipelineDesc {
                    label: "composite_pipeline",
                    layout: &composite_pipeline_layout,
                    module: shader,
                    fragment_entry: "fs_main",
                    target_format: format,
                    blend: None,
                    sample_count: 1,
                },
            )
        };
        let composite_pipeline = make_composite(&composite_shader, TextureFormat::Rgba8UnormSrgb)?;
        let composite_pipeline_bgra_srgb = make_composite(&composite_shader, TextureFormat::Bgra8UnormSrgb)?;
        let composite_pipeline_rgba_unorm = make_composite(&encoded_shader, TextureFormat::Rgba8Unorm)?;
        let composite_pipeline_bgra_unorm = make_composite(&encoded_shader, TextureFormat::Bgra8Unorm)?;
        let composite_pipeline_rgba16_float = make_composite(&composite_shader, TextureFormat::Rgba16Float)?;

        Ok(Self {
            tonemap_pipeline,
            tonemap_pipeline_bgra_srgb,
            tonemap_pipeline_rgba_unorm,
            tonemap_pipeline_bgra_unorm,
            tonemap_bg_layout,
            composite_pipeline,
            composite_pipeline_bgra_srgb,
            composite_pipeline_rgba_unorm,
            composite_pipeline_bgra_unorm,
            composite_pipeline_rgba16_float,
            composite_bg_layout,
            sampler,
        })
    }

    pub fn composite_pipeline_for(&self, format: TextureFormat) -> Option<&RenderPipeline> {
        match format {
            TextureFormat::Rgba8UnormSrgb => Some(&self.composite_pipeline),
            TextureFormat::Bgra8UnormSrgb => Some(&self.composite_pipeline_bgra_srgb),
            TextureFormat::Rgba8Unorm => Some(&self.composite_pipeline_rgba_unorm),
            TextureFormat::Bgra8Unorm => Some(&self.composite_pipeline_bgra_unorm),
            TextureFormat::Rgba16Float => Some(&self.composite_pipeline_rgba16_float),
            _ => None,
        }
    }

    pub fn tonemap_pipeline_for(&self, format: TextureFormat) -> Option<&RenderPipeline> {
        match format {
            TextureFormat::Rgba8UnormSrgb => Some(&self.tonemap_pipeline),
            TextureFormat::Bgra8UnormSrgb => Some(&self.tonemap_pipeline_bgra_srgb),
            TextureFormat::Rgba8Unorm => Some(&self.tonemap_pipeline_rgba_unorm),
            TextureFormat::Bgra8Unorm => Some(&self.tonemap_pipeline_bgra_unorm),
            _ => None,
        }
    }
}

#[cfg(feature = "shader-authoring")]
pub(crate) const TONEMAP_SHADER_SRC: &str = concat!(
    "#import \"../fullscreen.wgsl\"\n",
    "#import \"../common/math.wgsl\"\n\n",
    "@group(0) @binding(0) var hdr_texture: texture_2d<f32>;\n",
    "@group(0) @binding(1) var hdr_sampler: sampler;\n\n",
    "struct TonemapParams {\n",
    "    contrast: f32,\n",
    "    _padding0: f32,\n",
    "    _padding1: vec2<f32>,\n",
    "};\n\n",
    "@group(0) @binding(2) var<uniform> params: TonemapParams;\n\n",
    "fn aces_filmic(x: vec3<f32>) -> vec3<f32> {\n",
    "    let a = 2.51;\n",
    "    let b = 0.03;\n",
    "    let c = 2.43;\n",
    "    let d = 0.59;\n",
    "    let e = 0.14;\n",
    "    return saturate3((x * (a * x + b)) / (x * (c * x + d) + e));\n",
    "}\n\n",
    "@fragment\n",
    "fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {\n",
    // `hdr` holds light the camera has already exposed.
    "    let hdr = textureSample(hdr_texture, hdr_sampler, in.uv).rgb;\n",
    "    let contrasted = max((hdr - vec3<f32>(0.5)) * params.contrast + vec3<f32>(0.5), vec3<f32>(0.0));\n",
    "    let mapped = aces_filmic(contrasted);\n",
    // The LDR target is an `*Srgb` format, so the hardware applies the
    // linear->sRGB encode on store. Emitting sRGB here too gamma-encodes
    // twice, washing every dark color toward white. Output linear.
    "    return vec4<f32>(mapped, 1.0);\n",
    "}\n",
);
