use std::collections::HashMap;
use std::sync::Mutex;

use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;
use wgpu::util::DeviceExt;

use super::{ImmediatePrimitiveBatch, ImmediateVertex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ImmediatePipelineKey {
    pub color_format: wgpu::TextureFormat,
    pub depth_format: Option<wgpu::TextureFormat>,
    pub sample_count: u32,
}

struct ImmediatePipelineSet {
    lines: wgpu::RenderPipeline,
    triangles: wgpu::RenderPipeline,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ImmediateViewUniform {
    view_projection: [[f32; 4]; 4],
}

pub struct ImmediateDrawGpu {
    bind_group_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    pipelines: Mutex<HashMap<ImmediatePipelineKey, ImmediatePipelineSet>>,
}

impl Resource for ImmediateDrawGpu {}

impl ImmediateDrawGpu {
    pub fn new(gpu: &GpuDevice) -> Self {
        let device = gpu.device();
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("acacia.immediate.view_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("acacia.immediate.pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("acacia.immediate.shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!(concat!(env!("OUT_DIR"), "/shaders/debug/immediate.wgsl")).into(),
            ),
        });

        Self {
            bind_group_layout,
            pipeline_layout,
            shader,
            pipelines: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
        view_projection: [[f32; 4]; 4],
        batch: &ImmediatePrimitiveBatch,
    ) {
        if batch.is_empty() {
            return;
        }
        let format_features = gpu
            .adapter()
            .get_texture_format_features(key.color_format);
        if !format_features
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            || !format_features
                .flags
                .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
        {
            return;
        }

        let device = gpu.device();
        let uniform = ImmediateViewUniform { view_projection };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.immediate.view_uniform"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.immediate.view_bind_group"),
            layout: &self.bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let line_buffer = (!batch.lines.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("acacia.immediate.line_vertices"),
                contents: bytemuck::cast_slice(&batch.lines),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let triangle_buffer = (!batch.triangles.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("acacia.immediate.triangle_vertices"),
                contents: bytemuck::cast_slice(&batch.triangles),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        let mut cache = self.pipelines.lock().unwrap();
        let pipelines = cache
            .entry(key)
            .or_insert_with(|| self.create_pipeline_set(device, key));

        pass.set_bind_group(0, &bind_group, &[]);
        if let Some(buffer) = triangle_buffer.as_ref() {
            pass.set_pipeline(&pipelines.triangles);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..batch.triangles.len() as u32, 0..1);
        }
        if let Some(buffer) = line_buffer.as_ref() {
            pass.set_pipeline(&pipelines.lines);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..batch.lines.len() as u32, 0..1);
        }
    }

    fn create_pipeline_set(
        &self,
        device: &wgpu::Device,
        key: ImmediatePipelineKey,
    ) -> ImmediatePipelineSet {
        ImmediatePipelineSet {
            lines: self.create_pipeline(device, key, wgpu::PrimitiveTopology::LineList),
            triangles: self.create_pipeline(device, key, wgpu::PrimitiveTopology::TriangleList),
        }
    }

    fn create_pipeline(
        &self,
        device: &wgpu::Device,
        key: ImmediatePipelineKey,
        topology: wgpu::PrimitiveTopology,
    ) -> wgpu::RenderPipeline {
        let attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 12,
                shader_location: 1,
            },
        ];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ImmediateVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let depth_stencil = key.depth_format.map(|format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(match topology {
                wgpu::PrimitiveTopology::LineList => "acacia.immediate.lines",
                _ => "acacia.immediate.triangles",
            }),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: key.color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: key.sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}
