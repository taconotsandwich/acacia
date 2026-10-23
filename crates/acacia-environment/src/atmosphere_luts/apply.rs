//! Spectral atmosphere composite, preserving the sky and MSAA coverage.
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::*;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_material::{CameraUniformBuffer, PipelineTarget};
use acacia_render::{RenderGraph, RenderTargetSettings};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};

use super::aerial::{self, LUMINANCE, TRANSMITTANCE};
use super::gpu::{sampler_entry, uniform_entry};
use super::AtmosphereLuts;

pub(crate) struct ApplyGpu {
    target: PipelineTarget,
    multiply: RenderPipeline,
    add: RenderPipeline,
    layout: BindGroupLayout,
    sampler: Sampler,
}

impl ApplyGpu {
    pub(crate) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        target: PipelineTarget,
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
        let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("atmosphere apply"),
            entries: &[
                uniform_entry(0),
                texture(1, TextureSampleType::Depth, TextureViewDimension::D2),
                texture(
                    2,
                    TextureSampleType::Float { filterable: true },
                    TextureViewDimension::D3,
                ),
                texture(
                    3,
                    TextureSampleType::Float { filterable: true },
                    TextureViewDimension::D3,
                ),
                sampler_entry(4),
            ],
        })?;
        let package = library.package(&VariantKey::new("atmosphere_apply", BTreeSet::new()))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("atmosphere apply"),
            package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("atmosphere apply"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let pipeline = |entry_point, src_factor, dst_factor| {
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
                        format: target.hdr_format,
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
                depth_stencil: (target.sample_count > 1).then_some(DepthStencilState {
                    format: target.depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(CompareFunction::Greater),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    count: target.sample_count,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        Ok(Self {
            target,
            multiply: pipeline("fs_transmittance", BlendFactor::Zero, BlendFactor::Src)?,
            add: pipeline("fs_luminance", BlendFactor::One, BlendFactor::One)?,
            layout,
            sampler: gpu.create_sampler(&SamplerDescriptor {
                label: Some("atmosphere apply"),
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            })?,
        })
    }
}

pub(super) fn build(graph: &mut RenderGraph, world: &World, slices: u32) {
    if !graph.has_resource("hdr") || !graph.has_resource("depth") {
        return;
    }
    let Some(luts) = world.get_resource::<AtmosphereLuts>() else {
        return;
    };
    let Some(lut) = luts.gpu.as_ref() else {
        return;
    };
    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        return;
    };
    let Some(camera) = world
        .get_resource::<CameraUniformBuffer>()
        .map(|camera| camera.buffer)
    else {
        return;
    };
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = PipelineTarget {
        sample_count: graph.sample_count(),
        ..PipelineTarget::of(&settings)
    };
    let pipeline = {
        let mut cache = lut.aerial.apply.lock().unwrap();
        if let Some(pipeline) = cache.iter().find(|pipeline| pipeline.target == target) {
            Arc::clone(pipeline)
        } else {
            match ApplyGpu::new(&gpu, shaders.library(), target) {
                Ok(pipeline) => {
                    let pipeline = Arc::new(pipeline);
                    cache.push(Arc::clone(&pipeline));
                    pipeline
                }
                Err(error) => {
                    tracing::error!("Atmosphere apply pipeline: {error}");
                    return;
                }
            }
        }
    };
    if !aerial::build(graph, world, slices) {
        return;
    }
    composite(graph, pipeline, camera);
}

pub(crate) fn composite(
    graph: &mut RenderGraph,
    pipeline: Arc<ApplyGpu>,
    camera: acacia_gpu::BufferHandle,
) {
    let target = pipeline.target;
    graph.add_pass("atmosphere_apply", |builder| {
        builder.read("depth");
        builder.read(LUMINANCE);
        builder.read(TRANSMITTANCE);
        if target.sample_count > 1 {
            builder.read_depth("depth");
        }
        builder.write_color("hdr", target.hdr_format);
        builder.set_execute(move |context, resources| {
            let mut draw = || -> Result<(), GpuError> {
                let handle = |name| {
                    resources
                        .resource_names
                        .get(name)
                        .and_then(|id| resources.allocations.texture_handle(*id))
                        .ok_or_else(|| {
                            GpuError::Command(format!("missing atmosphere input {name}"))
                        })
                };
                let depth = resources.textures.texture(handle("depth")?)?.create_view(
                    &TextureViewDescriptor {
                        aspect: TextureAspect::DepthOnly,
                        ..Default::default()
                    },
                );
                let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
                    label: Some("atmosphere apply"),
                    layout: &pipeline.layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: resources.buffers.get(camera)?.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(&depth),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: BindingResource::TextureView(
                                resources.textures.view(handle(LUMINANCE)?)?,
                            ),
                        },
                        BindGroupEntry {
                            binding: 3,
                            resource: BindingResource::TextureView(
                                resources.textures.view(handle(TRANSMITTANCE)?)?,
                            ),
                        },
                        BindGroupEntry {
                            binding: 4,
                            resource: BindingResource::Sampler(&pipeline.sampler),
                        },
                    ],
                })?;
                let pass = context.pass();
                pass.set_bind_group(0, &group, &[]);
                pass.set_pipeline(&pipeline.multiply);
                pass.draw(0..3, 0..1);
                pass.set_pipeline(&pipeline.add);
                pass.draw(0..3, 0..1);
                Ok(())
            };
            if let Err(error) = draw() {
                tracing::error!("Atmosphere apply: {error}");
            }
        });
    });
}
