use crate::fullscreen::{SingleFullscreenPipelineDesc, create_single_layout_fullscreen_pipeline};
use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, BufferInitDescriptor,
    RenderPipeline, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_render::{RenderResources, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, SamplerBindingType,
    SamplerDescriptor, TextureSampleType, TextureViewDimension,
};
use acacia_rhi::{BufferUsages, ShaderStages};

use super::Pass;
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
        let pipeline = create_single_layout_fullscreen_pipeline(
            gpu,
            SingleFullscreenPipelineDesc {
                label: kind.output(),
                bind_group_layout: &layout,
                module: &module,
                fragment_entry: kind.entry(),
                target_format: key.target_format,
                blend: None,
                sample_count: key.sample_count,
            },
        )?;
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
        entries.push(entry(6, BindingType::Sampler(SamplerBindingType::Filtering)));
    }
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries.to_vec()).with_label(kind.output()))
}

#[derive(Clone, Copy)]
pub(super) struct BindInputs {
    pub(super) scene: VirtualResourceId,
    pub(super) depth: Option<VirtualResourceId>,
    pub(super) motion: Option<VirtualResourceId>,
    pub(super) reactive: Option<VirtualResourceId>,
    pub(super) velocity: Option<VirtualResourceId>,
}

pub(super) fn bind_group(
    resources: &RenderResources<'_>,
    layout: &BindGroupLayout,
    kind: Pass,
    inputs: BindInputs,
    params: &MotionBlurParamsGpu,
) -> Option<BindGroup> {
    let gpu = resources.gpu;
    let (scene, _) = texture_view(resources, inputs.scene)?;
    let buffer = gpu
        .create_buffer_init(&BufferInitDescriptor {
            label: Some(kind.output()),
            contents: &params.encode(),
            usage: BufferUsages::UNIFORM,
        })
        .ok()?;
    let depth = match inputs.depth {
        Some(id) => Some(depth_view(resources, id)?),
        None => None,
    };
    let sampler = if kind == Pass::Reconstruct {
        Some(
            gpu.create_sampler(&SamplerDescriptor {
                label: Some(kind.output().into()),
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
        let motion = match inputs.motion {
            Some(id) => texture_view(resources, id)?.0,
            None => scene,
        };
        let reactive = match inputs.reactive {
            Some(id) => texture_view(resources, id)?.0,
            None => scene,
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
    if let Some(velocity_id) = inputs.velocity {
        let velocity = texture_view(resources, velocity_id)?.0;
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
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some(kind.output()),
        layout,
        entries: &entries,
    })
    .ok()
}
