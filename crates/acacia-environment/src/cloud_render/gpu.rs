mod temporal;

use std::collections::BTreeSet;

use acacia_core::{CompareFunction, FilterMode};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePass, ComputePipeline,
    ComputePipelineDescriptor, FragmentState, PipelineLayout, PipelineLayoutDescriptor, RenderPass, RenderPipeline,
    RenderPipelineDescriptor, Sampler, ShaderModule, ShaderModuleDescriptor, TextureView, VertexState,
};
use acacia_gpu::{GpuBufferId, GpuDevice, GpuError, GpuTextureId};
use acacia_material::PipelineTarget;
use acacia_render::{RenderResources, RenderTargetSettings, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, ColorTargetState, ColorWrites, DepthStencilState, MultisampleState, PrimitiveState, SamplerDescriptor,
    ShaderStages, StorageTextureAccess, TextureAspect, TextureFormat, TextureSampleType, TextureViewDescriptor,
    TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::inputs::{CloudInputs, sampler, uniform};

#[derive(Clone, Copy)]
pub(super) struct MarchIds {
    pub raw: [VirtualResourceId; 4],
    pub depth: VirtualResourceId,
    pub previous: Option<[VirtualResourceId; 4]>,
}

pub(in crate::cloud_render) use temporal::ResolveIds;

pub(super) struct CloudGpu {
    pub target: PipelineTarget,
    pub inputs: CloudInputs,
    pub(super) temporal: temporal::TemporalGpu,
    view: BindGroupLayout,
    march: ComputePipeline,
    composite_layout: BindGroupLayout,
    composite: Vec<RenderPipeline>,
    clamp: Sampler,
}

impl CloudGpu {
    pub fn new(gpu: &GpuDevice, library: &ShaderLibrary, settings: &RenderTargetSettings) -> Result<Self, ShaderError> {
        let inputs = CloudInputs::new(gpu)?;
        let view = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform(0),
                storage(1, TextureFormat::Rgba16Float),
                sampled(2, TextureSampleType::Depth, ShaderStages::COMPUTE),
                storage(3, TextureFormat::Rgba16Float),
                storage(4, TextureFormat::Rgba32Float),
                storage(5, TextureFormat::Rgba32Float),
                uniform(6),
                sampled(7, TextureSampleType::Float { filterable: false }, ShaderStages::COMPUTE),
                sampled(8, TextureSampleType::Float { filterable: false }, ShaderStages::COMPUTE),
                sampled(9, TextureSampleType::Float { filterable: false }, ShaderStages::COMPUTE),
                sampled(
                    10,
                    TextureSampleType::Float { filterable: false },
                    ShaderStages::COMPUTE,
                ),
            ])
            .with_label("cloud view"),
        )?;
        let module = shader_module(gpu, library, "cloud_view")?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud march"),
            bind_group_layouts: &[Some(&view), Some(&inputs.layout)],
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
        let mut camera = uniform(0);
        camera.visibility = ShaderStages::FRAGMENT;
        let mut filtering = sampler(5);
        filtering.visibility = ShaderStages::FRAGMENT;
        let float = TextureSampleType::Float { filterable: true };
        let composite_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                camera,
                sampled(1, float, ShaderStages::FRAGMENT),
                sampled(2, float, ShaderStages::FRAGMENT),
                sampled(
                    3,
                    TextureSampleType::Float { filterable: false },
                    ShaderStages::FRAGMENT,
                ),
                sampled(4, TextureSampleType::Depth, ShaderStages::FRAGMENT),
                filtering,
            ])
            .with_label("cloud composite"),
        )?;
        let module = shader_module(gpu, library, "cloud_composite")?;
        let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("cloud composite"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        })?;
        let mut composite = vec![composite_pipeline(
            gpu,
            &module,
            &layout,
            settings,
            "fs_surface",
            CompareFunction::Greater,
        )?];
        if settings.sample_count() > 1 {
            composite.push(composite_pipeline(
                gpu,
                &module,
                &layout,
                settings,
                "fs_background",
                CompareFunction::LessEqual,
            )?);
        }
        let clamp = gpu.create_sampler(&SamplerDescriptor {
            label: Some("cloud background".into()),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let temporal = temporal::TemporalGpu::new(gpu, library, &inputs.layout)?;
        Ok(Self {
            target: PipelineTarget::of(settings),
            inputs,
            temporal,
            view,
            march,
            composite_layout,
            composite,
            clamp,
        })
    }

    pub fn march(
        &self,
        pass: &mut ComputePass<'_>,
        resources: &RenderResources<'_>,
        camera: GpuBufferId,
        inputs: &BindGroup,
        temporal: &super::temporal::TemporalPass,
        ids: MarchIds,
    ) -> Result<(), GpuError> {
        let [transport, background, cloud_depth, metadata] = ids.raw;
        let size = resources.textures.texture(resource(resources, transport)?)?.size();
        let depth_size = resources.textures.texture(resource(resources, ids.depth)?)?.size();
        temporal.populate_march_params(
            resources,
            (size.width, size.height),
            (depth_size.width, depth_size.height),
        )?;
        let views = [
            (1, transport, false),
            (2, ids.depth, true),
            (3, background, false),
            (4, cloud_depth, false),
            (5, metadata, false),
        ]
        .map(|(binding, id, is_depth)| resource_view(resources, id, is_depth).map(|view| (binding, view)))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
        let mut entries = vec![BindGroupEntry {
            binding: 0,
            resource: resources.buffers.get(camera)?.as_entire_binding(),
        }];
        entries.extend(views.iter().map(|(binding, view)| BindGroupEntry {
            binding: *binding,
            resource: BindingResource::TextureView(view),
        }));
        let previous = self.temporal.previous_views(resources, ids.previous)?;
        entries.push(BindGroupEntry {
            binding: 6,
            resource: temporal.buffer.as_entire_binding(),
        });
        entries.extend(previous.iter().enumerate().map(|(index, view)| BindGroupEntry {
            binding: index as u32 + 7,
            resource: BindingResource::TextureView(view),
        }));
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud view"),
            layout: &self.view,
            entries: &entries,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
        })?;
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
        camera: GpuBufferId,
        fields: [VirtualResourceId; 3],
        depth: VirtualResourceId,
    ) -> Result<(), GpuError> {
        let views = [
            (1, fields[0], false),
            (2, fields[1], false),
            (3, fields[2], false),
            (4, depth, true),
        ]
        .map(|(binding, id, is_depth)| resource_view(resources, id, is_depth).map(|view| (binding, view)))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
        let mut entries = vec![
            BindGroupEntry {
                binding: 0,
                resource: resources.buffers.get(camera)?.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 5,
                resource: BindingResource::Sampler(&self.clamp),
            },
        ];
        entries.extend(views.iter().map(|(binding, view)| BindGroupEntry {
            binding: *binding,
            resource: BindingResource::TextureView(view),
        }));
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("cloud composite"),
            layout: &self.composite_layout,
            entries: &entries,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
        })?;
        pass.set_bind_group(0, &group, &[]);
        for pipeline in &self.composite {
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }
}

fn shader_module(gpu: &GpuDevice, library: &ShaderLibrary, name: &str) -> Result<ShaderModule, ShaderError> {
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package: library.package(&VariantKey::new(name, BTreeSet::new()))?,
    })?)
}

fn sampled(binding: u32, sample_type: TextureSampleType, visibility: ShaderStages) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn storage(binding: u32, format: TextureFormat) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format,
            view_dimension: TextureViewDimension::D2,
        },
        count: None,
    }
}

fn composite_pipeline(
    gpu: &GpuDevice,
    module: &ShaderModule,
    layout: &PipelineLayout,
    settings: &RenderTargetSettings,
    entry_point: &str,
    compare: CompareFunction,
) -> Result<RenderPipeline, GpuError> {
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("cloud composite"),
        layout: Some(layout),
        vertex: VertexState {
            module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module,
            entry_point: Some(entry_point),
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
        depth_stencil: (settings.sample_count() > 1).then_some(DepthStencilState {
            format: settings.depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(compare),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: MultisampleState {
            count: settings.sample_count(),
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn resource(resources: &RenderResources<'_>, id: VirtualResourceId) -> Result<GpuTextureId, GpuError> {
    resources
        .allocations
        .texture_handle(id)
        .ok_or_else(|| GpuError::Command("missing cloud input".into()))
}

fn resource_view(
    resources: &RenderResources<'_>,
    id: VirtualResourceId,
    is_depth: bool,
) -> Result<TextureView, GpuError> {
    Ok(resources
        .textures
        .texture(resource(resources, id)?)?
        .create_view(&TextureViewDescriptor {
            aspect: if is_depth {
                TextureAspect::DepthOnly
            } else {
                TextureAspect::All
            },
            ..Default::default()
        }))
}
