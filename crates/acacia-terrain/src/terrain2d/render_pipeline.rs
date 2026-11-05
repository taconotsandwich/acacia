use std::collections::BTreeSet;

use acacia_gpu::{GpuDevice, GpuError, api::*};
use acacia_render2d::{AlphaMode, RenderPassTarget2D, blend_state_for};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub(super) fn shape_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("terrain2d.shape_layout"),
        entries: &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

pub(super) fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    view: &BindGroupLayout,
    shape: &BindGroupLayout,
    texture: &BindGroupLayout,
    target: RenderPassTarget2D,
) -> Result<RenderPipeline, ShaderError> {
    let mut defines = BTreeSet::new();
    if target.lit {
        defines.insert("LIT".to_owned());
    }
    if !target.color_format.is_srgb() {
        defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_owned());
    }
    let package = shaders.package(&VariantKey::new("terrain2d", defines))?;
    let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("terrain2d.shader"),
        package,
    })?;
    let lit_layouts = [Some(view), Some(shape), Some(texture), Some(texture)];
    let unlit_layouts = [Some(view), Some(shape), Some(texture)];
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("terrain2d.pipeline_layout"),
        bind_group_layouts: if target.lit {
            &lit_layouts
        } else {
            &unlit_layouts
        },
        immediate_size: 0,
    })?;
    let color = Some(ColorTargetState {
        format: target.color_format,
        blend: Some(blend_state_for(AlphaMode::Premultiplied)),
        write_mask: ColorWrites::ALL,
    });
    let lit_targets = [
        color,
        Some(ColorTargetState {
            format: acacia_render2d::pipeline::SPRITE_NORMAL_FORMAT,
            blend: None,
            write_mask: ColorWrites::ALL,
        }),
    ];
    let unlit_targets = [color];
    Ok(gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("terrain2d.pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[VertexBufferLayout {
                array_stride: 32,
                step_mode: VertexStepMode::Vertex,
                attributes: &[
                    VertexAttribute {
                        format: VertexFormat::Float32x2,
                        offset: 0,
                        shader_location: 0,
                    },
                    VertexAttribute {
                        format: VertexFormat::Float32x2,
                        offset: 8,
                        shader_location: 1,
                    },
                    VertexAttribute {
                        format: VertexFormat::Float32x2,
                        offset: 16,
                        shader_location: 2,
                    },
                    VertexAttribute {
                        format: VertexFormat::Float32x2,
                        offset: 24,
                        shader_location: 3,
                    },
                ],
            }],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: if target.lit {
                &lit_targets
            } else {
                &unlit_targets
            },
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState::default(),
        depth_stencil: None,
        multisample: MultisampleState {
            count: target.sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })?)
}
