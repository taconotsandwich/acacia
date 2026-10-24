use std::collections::BTreeSet;

use acacia_gpu::api::*;
use acacia_gpu::{BufferHandle, GpuDevice, GpuError, TextureHandle};
use acacia_material::PipelineTarget;
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::params::GpuClouds;
use super::TRANSPORT;

pub(super) struct CloudGpu {
    pub target: PipelineTarget,
    params: Buffer,
    empty_sky: Buffer,
    inputs: BindGroupLayout,
    view: BindGroupLayout,
    march: ComputePipeline,
    composite_layout: BindGroupLayout,
    composite: RenderPipeline,
    repeat: Sampler,
    clamp: Sampler,
}

impl CloudGpu {
    pub fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let inputs = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("cloud inputs"),
            entries: &[
                uniform(0),
                texture(1, TextureViewDimension::D3),
                texture(2, TextureViewDimension::D3),
                texture(3, TextureViewDimension::D2),
                sampler(4),
                uniform(5),
            ],
        })?;
        let view = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("cloud view"),
            entries: &[
                uniform(0),
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::StorageTexture {
                        access: StorageTextureAccess::WriteOnly,
                        format: TextureFormat::Rgba16Float,
                        view_dimension: TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        })?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("cloud march"),
            package: library.package(&VariantKey::new("cloud_view", BTreeSet::new()))?,
        })?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud march"),
            bind_group_layouts: &[Some(&view), Some(&inputs)],
            immediate_size: 0,
        })?;
        let march = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("cloud march"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        let mut entries = [texture(0, TextureViewDimension::D2), sampler(1)];
        for entry in &mut entries {
            entry.visibility = ShaderStages::FRAGMENT;
        }
        let composite_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("cloud composite"),
            entries: &entries,
        })?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("cloud composite"),
            package: library.package(&VariantKey::new("cloud_composite", BTreeSet::new()))?,
        })?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud composite"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        })?;
        let composite = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("cloud composite"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: settings.hdr_format,
                    blend: Some(BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::One,
                            dst_factor: BlendFactor::SrcAlpha,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent::REPLACE,
                    }),
                    write_mask: ColorWrites::RED | ColorWrites::GREEN | ColorWrites::BLUE,
                })],
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: settings.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: settings.sample_count(),
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })?;
        let repeat = gpu.create_sampler(&SamplerDescriptor {
            label: Some("cloud repeat"),
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            address_mode_w: AddressMode::Repeat,
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let clamp = gpu.create_sampler(&SamplerDescriptor {
            label: Some("cloud transport"),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let params = gpu.create_buffer(&BufferDescriptor {
            label: Some("cloud parameters"),
            size: std::mem::size_of::<GpuClouds>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        })?;
        let empty_sky = gpu.create_buffer(&BufferDescriptor {
            label: Some("cloud empty sky"),
            size: (acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS * 16) as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        })?;
        gpu.write_buffer(
            &empty_sky,
            0,
            &[0; acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS * 16],
        )?;
        Ok(Self {
            empty_sky,
            target: PipelineTarget::of(settings),
            params,
            inputs,
            view,
            march,
            composite_layout,
            composite,
            repeat,
            clamp,
        })
    }

    pub fn prepare(
        &self,
        gpu: &GpuDevice,
        params: &GpuClouds,
        noise: &[Texture; 2],
        weather: &TextureView,
        sky: Option<&Buffer>,
    ) -> Result<BindGroup, GpuError> {
        gpu.write_buffer(&self.params, 0, bytemuck::bytes_of(params))?;
        let views = noise
            .each_ref()
            .map(|texture| texture.create_view(&TextureViewDescriptor::default()));
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud inputs"),
            layout: &self.inputs,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&views[0]),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&views[1]),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(weather),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&self.repeat),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: sky.unwrap_or(&self.empty_sky).as_entire_binding(),
                },
            ],
        })
    }

    pub fn march(
        &self,
        pass: &mut ComputePass<'_>,
        resources: &RenderResources<'_>,
        camera: BufferHandle,
        inputs: &BindGroup,
    ) -> Result<(), GpuError> {
        let target = output(resources)?;
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud view"),
            layout: &self.view,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: resources.buffers.get(camera)?.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(resources.textures.view(target)?),
                },
            ],
        })?;
        let size = resources.textures.texture(target)?.size();
        pass.set_pipeline(&self.march);
        pass.set_bind_group(0, &group, &[]);
        pass.set_bind_group(1, inputs, &[]);
        pass.dispatch_workgroups(size.width.div_ceil(8), size.height.div_ceil(8), 1);
        Ok(())
    }

    pub fn composite(
        &self,
        pass: &mut RenderPass<'_>,
        resources: &RenderResources<'_>,
    ) -> Result<(), GpuError> {
        let target = output(resources)?;
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud composite"),
            layout: &self.composite_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(resources.textures.view(target)?),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.clamp),
                },
            ],
        })?;
        pass.set_pipeline(&self.composite);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        Ok(())
    }
}

fn output(resources: &RenderResources<'_>) -> Result<TextureHandle, GpuError> {
    resources
        .resource_names
        .get(TRANSPORT)
        .and_then(|id| resources.allocations.texture_handle(*id))
        .ok_or_else(|| GpuError::Command("missing cloud transport".into()))
}

fn uniform(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture(binding: u32, view_dimension: TextureViewDimension) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}
