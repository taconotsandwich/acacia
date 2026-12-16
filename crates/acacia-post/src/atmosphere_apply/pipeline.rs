use std::collections::BTreeSet;

use acacia_core::{CompareFunction, FilterMode};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler,
    ShaderModuleDescriptor, VertexState,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, MultisampleState,
    PrimitiveState, SamplerBindingType, SamplerDescriptor, ShaderStages, StencilState, TextureSampleType,
    TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::{ApplyTarget, Media};

pub(crate) struct ApplyGpu {
    pub(super) target: ApplyTarget,
    pub(super) media: Media,
    pub(super) layout: BindGroupLayout,
    pub(super) sampler: Sampler,
    pub(super) surface: [RenderPipeline; 2],
    pub(super) background: Option<[RenderPipeline; 2]>,
}

impl ApplyGpu {
    pub(super) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        target: ApplyTarget,
        media: Media,
    ) -> Result<Self, ShaderError> {
        let texture = |binding, sample_type, view_dimension| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type,
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let mut entries = vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1, TextureSampleType::Depth, TextureViewDimension::D2),
            BindGroupLayoutEntry {
                binding: 4,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ];
        let mut defines = BTreeSet::new();
        if media.atmosphere {
            defines.insert("ATMOSPHERE".into());
            for binding in [2, 3] {
                entries.push(texture(
                    binding,
                    TextureSampleType::Float { filterable: true },
                    TextureViewDimension::D3,
                ));
            }
        }
        if media.fog {
            defines.insert("FOG".into());
            entries.push(texture(
                5,
                TextureSampleType::Float { filterable: true },
                TextureViewDimension::D3,
            ));
        }
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("atmosphere apply"),
        )?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("atmosphere apply"),
            package: library.package(&VariantKey::new("atmosphere_apply", defines))?,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("atmosphere apply"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let pipeline = |entry_point, src_factor, dst_factor, compare| {
            gpu.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("atmosphere apply"),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    targets: &[Some(ColorTargetState {
                        format: target.color,
                        blend: Some(BlendState {
                            color: BlendComponent {
                                src_factor,
                                dst_factor,
                                operation: BlendOperation::Add,
                            },
                            alpha: BlendComponent::REPLACE,
                        }),
                        write_mask: ColorWrites::RED | ColorWrites::GREEN | ColorWrites::BLUE,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: (target.samples > 1).then_some(DepthStencilState {
                    format: target.depth,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(compare),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    count: target.samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let surface = [
            pipeline(
                "fs_transmittance",
                BlendFactor::Zero,
                BlendFactor::Src,
                CompareFunction::Greater,
            )?,
            pipeline(
                "fs_luminance",
                BlendFactor::One,
                BlendFactor::One,
                CompareFunction::Greater,
            )?,
        ];
        let background = if media.fog && target.samples > 1 {
            Some([
                pipeline(
                    "fs_sky_transmittance",
                    BlendFactor::Zero,
                    BlendFactor::Src,
                    CompareFunction::LessEqual,
                )?,
                pipeline(
                    "fs_sky_luminance",
                    BlendFactor::One,
                    BlendFactor::One,
                    CompareFunction::LessEqual,
                )?,
            ])
        } else {
            None
        };
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("atmosphere apply".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            target,
            media,
            layout,
            sampler,
            surface,
            background,
        })
    }
}
