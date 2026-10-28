use acacia_ecs::World;
use acacia_gpu::api::*;
use acacia_gpu::{GpuError, ShaderArtifactPackage};
use acacia_render::RenderResources;

pub(super) struct Pipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: RenderPipeline,
}

impl Pipeline {
    pub(super) fn build(
        resources: &RenderResources<'_>,
        world: &World,
        package: &ShaderArtifactPackage,
        format: TextureFormat,
        samples: u32,
    ) -> Result<Self, GpuError> {
        let gpu = resources.gpu;
        let texture = |binding, sample_type, multisampled| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled,
            },
            count: None,
        };
        let float = TextureSampleType::Float { filterable: false };
        let mut entries = vec![
            texture(0, float, samples > 1),
            texture(1, float, samples > 1),
            texture(2, float, false),
            texture(3, TextureSampleType::Uint, false),
            texture(4, TextureSampleType::Uint, false),
            texture(5, TextureSampleType::Uint, false),
            texture(6, TextureSampleType::Depth, false),
        ];
        entries.push(BindGroupLayoutEntry {
            binding: 7,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
        let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("subsurface"),
            entries: &entries,
        })?;
        let deferred = world.resource::<crate::DeferredLightingPipelineRes>();
        let camera_layout = resources
            .bind_groups
            .get_layout(deferred.layouts.camera_bg_layout)?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("subsurface"),
            bind_group_layouts: &[Some(camera_layout), Some(&layout)],
            immediate_size: 0,
        })?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("subsurface"),
            package,
        })?;
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("subsurface"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: (samples > 1).then_some(DepthStencilState {
                format: deferred.target.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })?;
        Ok(Self { layout, pipeline })
    }
}

pub(super) fn bind(
    resources: &RenderResources<'_>,
    world: &World,
    layout: &BindGroupLayout,
    source: &str,
    samples: u32,
) -> Option<BindGroup> {
    let texture = |name: &str, attachment: bool| {
        let id = *resources.resource_names.get(name)?;
        let handle = if attachment {
            resources.allocations.attachment_handle(id)?
        } else {
            resources.allocations.texture_handle(id)?
        };
        resources.textures.view(handle).ok()
    };
    let sharp = texture(source, samples > 1)?;
    let center = texture("sss_irradiance", samples > 1)?;
    let irradiance = texture("sss_irradiance", false)?;
    let albedo = texture("albedo", false)?;
    let normal = texture("normal", false)?;
    let model = texture("model", false)?;
    let depth_id = *resources.resource_names.get("depth")?;
    let depth_handle = resources.allocations.texture_handle(depth_id)?;
    let depth =
        resources
            .textures
            .texture(depth_handle)
            .ok()?
            .create_view(&TextureViewDescriptor {
                aspect: TextureAspect::DepthOnly,
                ..Default::default()
            });
    let profiles = world.get_resource::<crate::diffusion_profile::DiffusionProfileGpu>()?;
    let buffer = resources.buffers.get(profiles.buffer).ok()?;
    resources
        .gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("subsurface"),
            layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(sharp),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(center),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(irradiance),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(albedo),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(normal),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::TextureView(model),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: BindingResource::TextureView(&depth),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: buffer.as_entire_binding(),
                },
            ],
        })
        .ok()
}
