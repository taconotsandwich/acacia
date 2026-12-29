use acacia_core::CompareFunction;
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_render::{RenderResources, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ColorTargetState, ColorWrites,
    DepthStencilState, MultisampleState, PrimitiveState, ShaderStages, TextureAspect, TextureFormat, TextureSampleType,
    TextureViewDescriptor, TextureViewDimension,
};

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub(super) format: TextureFormat,
    pub(super) samples: u32,
    pub(super) depth_format: Option<TextureFormat>,
}

pub(super) struct Pipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: RenderPipeline,
}

impl Pipeline {
    pub(super) fn build(
        gpu: &GpuDevice,
        camera_layout: &BindGroupLayout,
        package: &ShaderArtifactPackage,
        target: Target,
    ) -> Result<Self, GpuError> {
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
            texture(0, float, target.samples > 1),
            texture(1, float, target.samples > 1),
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
        let layout =
            gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("subsurface"))?;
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
                    format: target.format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: target.depth_format.map(|format| DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: target.samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })?;
        Ok(Self { layout, pipeline })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Inputs {
    pub(super) sharp: VirtualResourceId,
    pub(super) irradiance: VirtualResourceId,
    pub(super) albedo: VirtualResourceId,
    pub(super) normal: VirtualResourceId,
    pub(super) model: VirtualResourceId,
    pub(super) depth: VirtualResourceId,
}

pub(super) fn bind(
    resources: &RenderResources<'_>,
    world: &World,
    layout: &BindGroupLayout,
    inputs: Inputs,
    samples: u32,
) -> Option<BindGroup> {
    let texture = |id: VirtualResourceId, attachment: bool| {
        let handle = if attachment {
            resources.allocations.attachment_handle(id)?
        } else {
            resources.allocations.texture_handle(id)?
        };
        resources.textures.view(handle).ok()
    };
    let sharp = texture(inputs.sharp, samples > 1)?;
    let center = texture(inputs.irradiance, samples > 1)?;
    let irradiance = texture(inputs.irradiance, false)?;
    let albedo = texture(inputs.albedo, false)?;
    let normal = texture(inputs.normal, false)?;
    let model = texture(inputs.model, false)?;
    let depth_handle = resources.allocations.texture_handle(inputs.depth)?;
    let depth = resources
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
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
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
