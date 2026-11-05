use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BufferBindingType, BufferInitDescriptor,
    ColorTargetState, FilterMode, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, SamplerBindingType,
    SamplerDescriptor, ShaderModuleDescriptor, TextureSampleType, TextureViewDimension,
    VertexState,
};
use acacia_gpu::{
    BufferUsages, ColorWrites, GpuDevice, GpuError, MultisampleState, PrimitiveState,
    ShaderArtifactPackage, ShaderStages,
};
use acacia_render::RenderResources;

use super::{DEPTH, MOTION, NEIGHBOURS, Pass, REACTIVE, TILES};
use crate::pipeline_cache::PostPipelineKey;
use crate::temporal_aa::gpu::{depth_view, texture_view};
use crate::uniforms::MotionBlurParamsGpu;

pub(super) struct Pipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: RenderPipeline,
}

impl Pipeline {
    pub(super) fn build(
        gpu: &GpuDevice,
        package: &ShaderArtifactPackage,
        kind: Pass,
        key: PostPipelineKey,
    ) -> Result<Self, GpuError> {
        let layout = layout(gpu, kind)?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some(kind.output()),
            package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(kind.output()),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(kind.output()),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState {
                count: key.sample_count,
                ..Default::default()
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some(kind.entry()),
                targets: &[Some(ColorTargetState {
                    format: key.target_format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })?;
        Ok(Self { layout, pipeline })
    }
}

fn layout(gpu: &GpuDevice, kind: Pass) -> Result<BindGroupLayout, GpuError> {
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let texture = |binding, sample_type| {
        entry(
            binding,
            BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
        )
    };
    let color = TextureSampleType::Float { filterable: true };
    let mut entries = vec![entry(
        0,
        BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )];
    if kind != Pass::Neighbour {
        entries.extend([
            texture(1, TextureSampleType::Depth),
            texture(2, color),
            texture(3, color),
        ]);
    }
    if kind != Pass::Tile {
        entries.push(texture(4, color));
    }
    if kind == Pass::Reconstruct {
        entries.push(texture(5, color));
        entries.push(entry(
            6,
            BindingType::Sampler(SamplerBindingType::Filtering),
        ));
    }
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(kind.output()),
        entries: &entries,
    })
}

pub(super) fn bind_group(
    resources: &RenderResources<'_>,
    layout: &BindGroupLayout,
    kind: Pass,
    scene: &str,
    params: &MotionBlurParamsGpu,
) -> Option<BindGroup> {
    let gpu = resources.gpu;
    let (scene, _) = texture_view(resources, scene)?;
    let buffer = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some(kind.output()),
            contents: &params.encode(),
            usage: BufferUsages::UNIFORM,
        })
        .ok()?;
    let depth = if kind == Pass::Neighbour {
        None
    } else {
        Some(depth_view(resources, DEPTH)?)
    };
    let sampler = if kind == Pass::Reconstruct {
        Some(
            gpu.create_sampler(&SamplerDescriptor {
                label: Some(kind.output()),
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            })
            .ok()?,
        )
    } else {
        None
    };
    let mut entries = vec![BindGroupEntry {
        binding: 0,
        resource: buffer.as_entire_binding(),
    }];
    if let Some(depth) = depth.as_ref() {
        let motion = if params.has_motion != 0 {
            texture_view(resources, MOTION)?.0
        } else {
            scene
        };
        let reactive = if params.has_reactive != 0 {
            texture_view(resources, REACTIVE)?.0
        } else {
            scene
        };
        entries.extend([
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(depth),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::TextureView(motion),
            },
            BindGroupEntry {
                binding: 3,
                resource: BindingResource::TextureView(reactive),
            },
        ]);
    }
    if kind != Pass::Tile {
        let velocity = texture_view(
            resources,
            if kind == Pass::Neighbour {
                TILES
            } else {
                NEIGHBOURS
            },
        )?
        .0;
        entries.push(BindGroupEntry {
            binding: 4,
            resource: BindingResource::TextureView(velocity),
        });
    }
    if let Some(sampler) = sampler.as_ref() {
        entries.push(BindGroupEntry {
            binding: 5,
            resource: BindingResource::TextureView(scene),
        });
        entries.push(BindGroupEntry {
            binding: 6,
            resource: BindingResource::Sampler(sampler),
        });
    }
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some(kind.output()),
        layout,
        entries: &entries,
    })
    .ok()
}
