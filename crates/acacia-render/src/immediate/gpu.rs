use std::collections::HashMap;
use std::sync::Mutex;

use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BufferBindingType, ColorTargetState, DepthStencilState,
    FragmentState, PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor,
    RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor,
    VertexBufferLayout, VertexState,
};
use acacia_gpu::{
    BlendState, BufferUsages, ColorWrites, CompareFunction, GpuDevice, GpuError, MultisampleState,
    PrimitiveState, PrimitiveTopology, ShaderArtifactPackage, ShaderStages, StencilState,
    StreamedBuffer, TextureFormat, TextureFormatFeatures, TextureUsages, VertexAttribute,
    VertexFormat, VertexStepMode,
};

use super::{ImmediateDrawLayer, ImmediatePrimitiveBatch, ImmediateVertex};
use crate::reactive::REACTIVE_FORMAT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ImmediatePipelineKey {
    pub color_format: TextureFormat,
    pub depth_format: Option<TextureFormat>,
    pub sample_count: u32,
    /// Whether the pass also writes what it covers into
    /// [`REACTIVE`](crate::reactive::REACTIVE), its second target.
    pub reactive: bool,
}

struct ImmediatePipelineSet {
    lines: RenderPipeline,
    triangles: RenderPipeline,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ImmediateViewUniform {
    view_projection: [[f32; 4]; 4],
}

/// The buffers a layer streams its view and its primitives through.
struct ImmediateStreams {
    view: StreamedBuffer,
    lines: StreamedBuffer,
    triangles: StreamedBuffer,
}

impl ImmediateStreams {
    fn new() -> Self {
        Self {
            view: StreamedBuffer::new("acacia.immediate.view_uniform", BufferUsages::UNIFORM),
            lines: StreamedBuffer::new("acacia.immediate.line_vertices", BufferUsages::VERTEX),
            triangles: StreamedBuffer::new(
                "acacia.immediate.triangle_vertices",
                BufferUsages::VERTEX,
            ),
        }
    }
}

pub struct ImmediateDrawGpu {
    bind_group_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    shader: ShaderModule,
    pipelines: Mutex<HashMap<ImmediatePipelineKey, ImmediatePipelineSet>>,
    depth_tested: ImmediateStreams,
    overlay: ImmediateStreams,
}

impl Resource for ImmediateDrawGpu {}

impl ImmediateDrawGpu {
    pub fn new(gpu: &GpuDevice, shader: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let bind_group_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("acacia.immediate.view_layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.immediate.pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.immediate.shader"),
            package: shader,
        })?;

        Ok(Self {
            bind_group_layout,
            pipeline_layout,
            shader,
            pipelines: Mutex::new(HashMap::new()),
            depth_tested: ImmediateStreams::new(),
            overlay: ImmediateStreams::new(),
        })
    }

    /// Draws `batch`, the primitives of `layer`, into `pass`.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
        view_projection: [[f32; 4]; 4],
        layer: ImmediateDrawLayer,
        batch: &ImmediatePrimitiveBatch,
    ) {
        if batch.is_empty() {
            return;
        }
        let Some(format) = gpu.texture_format_capabilities(key.color_format) else {
            return;
        };
        if !format
            .allowed_usages
            .contains(TextureUsages::RENDER_ATTACHMENT)
            || !format.features.contains(TextureFormatFeatures::BLENDABLE)
        {
            return;
        }

        let streams = match layer {
            ImmediateDrawLayer::DepthTested => &self.depth_tested,
            ImmediateDrawLayer::Overlay => &self.overlay,
        };
        let mut stream = |stream: &StreamedBuffer, bytes: &[u8]| {
            stream.write(gpu, bytes, |buffer, bytes| {
                pass.write_buffer_before(buffer, 0, bytes);
            })
        };
        let uniform = ImmediateViewUniform { view_projection };
        let Ok(uniform_buffer) = stream(&streams.view, bytemuck::bytes_of(&uniform)) else {
            return;
        };
        let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("acacia.immediate.view_bind_group"),
            layout: &self.bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        }) else {
            return;
        };

        let line_buffer = if batch.lines.is_empty() {
            None
        } else {
            stream(&streams.lines, bytemuck::cast_slice(&batch.lines)).ok()
        };
        let triangle_buffer = if batch.triangles.is_empty() {
            None
        } else {
            stream(&streams.triangles, bytemuck::cast_slice(&batch.triangles)).ok()
        };

        let mut cache = self.pipelines.lock().unwrap();
        if let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(key) {
            let Ok(pipelines) = self.create_pipeline_set(gpu, key) else {
                return;
            };
            entry.insert(pipelines);
        }
        let pipelines = &cache[&key];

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
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
    ) -> Result<ImmediatePipelineSet, GpuError> {
        Ok(ImmediatePipelineSet {
            lines: self.create_pipeline(gpu, key, PrimitiveTopology::LineList)?,
            triangles: self.create_pipeline(gpu, key, PrimitiveTopology::TriangleList)?,
        })
    }

    fn create_pipeline(
        &self,
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
        topology: PrimitiveTopology,
    ) -> Result<RenderPipeline, GpuError> {
        let attributes = [
            VertexAttribute {
                format: VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: 12,
                shader_location: 1,
            },
        ];
        let vertex_layout = VertexBufferLayout {
            array_stride: std::mem::size_of::<ImmediateVertex>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let depth_stencil = key.depth_format.map(|format| DepthStencilState {
            format,
            depth_write_enabled: Some(false),
            depth_compare: Some(CompareFunction::LessEqual),
            stencil: StencilState::default(),
            bias: Default::default(),
        });
        // The coverage blends as the colour does, so a pixel is as reactive
        // as the primitives over it are opaque.
        let blended = |format| {
            Some(ColorTargetState {
                format,
                blend: Some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })
        };
        let targets = [blended(key.color_format), blended(REACTIVE_FORMAT)];
        let (entry_point, targets) = if key.reactive {
            ("fs_reactive", &targets[..])
        } else {
            ("fs_main", &targets[..1])
        };

        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(match topology {
                PrimitiveTopology::LineList => "acacia.immediate.lines",
                _ => "acacia.immediate.triangles",
            }),
            layout: Some(&self.pipeline_layout),
            vertex: VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &self.shader,
                entry_point: Some(entry_point),
                targets,
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil,
            multisample: MultisampleState {
                count: key.sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}
