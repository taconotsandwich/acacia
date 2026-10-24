use std::collections::BTreeSet;

use acacia_gpu::api::*;
use acacia_gpu::{BufferHandle, GpuDevice, GpuError, TextureHandle};
use acacia_material::PipelineTarget;
use acacia_render::{RenderResources, RenderTargetSettings};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::inputs::{sampler, texture, uniform, CloudInputs};
use super::TRANSPORT;

pub(super) struct CloudGpu {
    pub target: PipelineTarget,
    pub inputs: CloudInputs,
    view: BindGroupLayout,
    march: ComputePipeline,
    composite_layout: BindGroupLayout,
    composite: RenderPipeline,
    clamp: Sampler,
}

impl CloudGpu {
    pub fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let inputs = CloudInputs::new(gpu)?;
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
        let clamp = gpu.create_sampler(&SamplerDescriptor {
            label: Some("cloud transport"),
            min_filter: FilterMode::Linear,
            mag_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            target: PipelineTarget::of(settings),
            inputs,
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
