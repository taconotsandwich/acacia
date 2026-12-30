use std::collections::HashMap;
use std::mem::size_of;
use std::sync::Mutex;

use acacia_core::CompareFunction;
use acacia_ecs::Resource;
use acacia_gizmos::{GizmoMarker, GizmoPrimitiveBatch, GizmoSegment, GizmoTriangle};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayout,
    PipelineLayoutDescriptor, RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderModule,
    ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError, ShaderArtifactPackage, StreamedBuffer};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendState, BufferBindingType, BufferUsages,
    ColorTargetState, ColorWrites, DepthStencilState, MultisampleState, PrimitiveState, PrimitiveTopology,
    ShaderStages, StencilState, TextureFormat, TextureFormatFeatures, TextureUsages, VertexAttribute,
    VertexBufferLayout, VertexFormat, VertexStepMode,
};

use crate::reactive::REACTIVE_FORMAT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GizmoPassKind {
    DepthVisible,
    DepthOccluded,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImmediateStreamSlot {
    DepthVisible,
    DepthOccluded,
    Overlay,
    Overlay2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ImmediatePipelineKey {
    pub color_format: TextureFormat,
    pub depth_format: Option<TextureFormat>,
    pub sample_count: u32,
    pub reactive: bool,
    pub pass_kind: GizmoPassKind,
}

struct ImmediatePipelineSet {
    segments: RenderPipeline,
    markers: RenderPipeline,
    triangles: RenderPipeline,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GizmoViewUniform {
    view_projection: [[f32; 4]; 4],
    viewport_size: [f32; 2],
    inv_viewport: [f32; 2],
}

/// Separate GPU ring buffers for one pass slot so draws inside the same `RenderPass`
/// never overwrite an earlier draw's streamed bytes.
struct ImmediateStreams {
    view: StreamedBuffer,
    segments: StreamedBuffer,
    markers: StreamedBuffer,
    triangles: StreamedBuffer,
}

impl ImmediateStreams {
    fn new(
        view_label: &'static str,
        segments_label: &'static str,
        markers_label: &'static str,
        triangles_label: &'static str,
    ) -> Self {
        Self {
            view: StreamedBuffer::new(view_label, BufferUsages::UNIFORM),
            segments: StreamedBuffer::new(segments_label, BufferUsages::VERTEX),
            markers: StreamedBuffer::new(markers_label, BufferUsages::VERTEX),
            triangles: StreamedBuffer::new(triangles_label, BufferUsages::VERTEX),
        }
    }
}

pub struct ImmediateDrawGpu {
    bind_group_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    line_shader: ShaderModule,
    marker_shader: ShaderModule,
    solid_shader: ShaderModule,
    pipelines: Mutex<HashMap<ImmediatePipelineKey, ImmediatePipelineSet>>,
    depth_visible: ImmediateStreams,
    depth_occluded: ImmediateStreams,
    overlay: ImmediateStreams,
    overlay_2d: ImmediateStreams,
}

impl Resource for ImmediateDrawGpu {}

impl ImmediateDrawGpu {
    pub fn new(
        gpu: &GpuDevice,
        line_shader_pkg: &ShaderArtifactPackage,
        marker_shader_pkg: &ShaderArtifactPackage,
        solid_shader_pkg: &ShaderArtifactPackage,
    ) -> Result<Self, GpuError> {
        let bind_group_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("acacia.gizmos.view_layout"),
        )?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.gizmos.pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })?;
        let line_shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.gizmos.line_shader"),
            package: line_shader_pkg,
        })?;
        let marker_shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.gizmos.marker_shader"),
            package: marker_shader_pkg,
        })?;
        let solid_shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.gizmos.solid_shader"),
            package: solid_shader_pkg,
        })?;

        Ok(Self {
            bind_group_layout,
            pipeline_layout,
            line_shader,
            marker_shader,
            solid_shader,
            pipelines: Mutex::new(HashMap::new()),
            depth_visible: ImmediateStreams::new(
                "acacia.gizmos.depth_visible.view",
                "acacia.gizmos.depth_visible.segments",
                "acacia.gizmos.depth_visible.markers",
                "acacia.gizmos.depth_visible.triangles",
            ),
            depth_occluded: ImmediateStreams::new(
                "acacia.gizmos.depth_occluded.view",
                "acacia.gizmos.depth_occluded.segments",
                "acacia.gizmos.depth_occluded.markers",
                "acacia.gizmos.depth_occluded.triangles",
            ),
            overlay: ImmediateStreams::new(
                "acacia.gizmos.overlay.view",
                "acacia.gizmos.overlay.segments",
                "acacia.gizmos.overlay.markers",
                "acacia.gizmos.overlay.triangles",
            ),
            overlay_2d: ImmediateStreams::new(
                "acacia.gizmos.overlay_2d.view",
                "acacia.gizmos.overlay_2d.segments",
                "acacia.gizmos.overlay_2d.markers",
                "acacia.gizmos.overlay_2d.triangles",
            ),
        })
    }

    /// Upload and draw SDF lines, markers, and solid triangles in `batch` into `pass`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
        stream_slot: ImmediateStreamSlot,
        view_projection: [[f32; 4]; 4],
        viewport_px: [u32; 2],
        batch: &GizmoPrimitiveBatch,
    ) {
        if batch.segments.is_empty() && batch.markers.is_empty() && batch.triangles.is_empty() {
            return;
        }
        let Some(format) = gpu.texture_format_capabilities(key.color_format) else {
            return;
        };
        if !format.allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT)
            || !format.features.contains(TextureFormatFeatures::BLENDABLE)
        {
            return;
        }

        let streams = match stream_slot {
            ImmediateStreamSlot::DepthVisible => &self.depth_visible,
            ImmediateStreamSlot::DepthOccluded => &self.depth_occluded,
            ImmediateStreamSlot::Overlay => &self.overlay,
            ImmediateStreamSlot::Overlay2D => &self.overlay_2d,
        };
        let mut stream = |target: &StreamedBuffer, bytes: &[u8]| {
            target.write(gpu, bytes, |buffer, data| {
                pass.write_buffer_before(buffer, 0, data);
            })
        };

        let w = viewport_px[0].max(1) as f32;
        let h = viewport_px[1].max(1) as f32;
        let uniform = GizmoViewUniform {
            view_projection,
            viewport_size: [w, h],
            inv_viewport: [1.0 / w, 1.0 / h],
        };
        let Ok(uniform_buffer) = stream(&streams.view, bytemuck::bytes_of(&uniform)) else {
            return;
        };
        let Ok(bind_group) = gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("acacia.gizmos.view_bind_group"),
            layout: &self.bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        }) else {
            return;
        };

        let tri_buf = (!batch.triangles.is_empty())
            .then(|| stream(&streams.triangles, bytemuck::cast_slice(&batch.triangles)).ok())
            .flatten();
        let seg_buf = (!batch.segments.is_empty())
            .then(|| stream(&streams.segments, bytemuck::cast_slice(&batch.segments)).ok())
            .flatten();
        let marker_buf = (!batch.markers.is_empty())
            .then(|| stream(&streams.markers, bytemuck::cast_slice(&batch.markers)).ok())
            .flatten();

        let mut cache = self.pipelines.lock().unwrap();
        if let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(key) {
            let Ok(pipelines) = self.create_pipeline_set(gpu, key) else {
                return;
            };
            entry.insert(pipelines);
        }
        let pipelines = &cache[&key];

        pass.set_bind_group(0, &bind_group, &[]);
        if let Some(buf) = tri_buf.as_ref() {
            pass.set_pipeline(&pipelines.triangles);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..3, 0..batch.triangles.len() as u32);
        }
        if let Some(buf) = seg_buf.as_ref() {
            pass.set_pipeline(&pipelines.segments);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..6, 0..batch.segments.len() as u32);
        }
        if let Some(buf) = marker_buf.as_ref() {
            pass.set_pipeline(&pipelines.markers);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..6, 0..batch.markers.len() as u32);
        }
    }

    fn create_pipeline_set(
        &self,
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
    ) -> Result<ImmediatePipelineSet, GpuError> {
        let seg_layout = VertexBufferLayout::new(
            size_of::<GizmoSegment>() as u64,
            VertexStepMode::Instance,
            vec![
                attr(VertexFormat::Float32x4, 0, 0),
                attr(VertexFormat::Float32x4, 16, 1),
                attr(VertexFormat::Float32x4, 32, 2),
                attr(VertexFormat::Float32x2, 48, 3),
                attr(VertexFormat::Uint32x2, 56, 4),
            ],
        );
        let marker_layout = VertexBufferLayout::new(
            size_of::<GizmoMarker>() as u64,
            VertexStepMode::Instance,
            vec![
                attr(VertexFormat::Float32x4, 0, 0),
                attr(VertexFormat::Float32x4, 16, 1),
                attr(VertexFormat::Uint32x4, 32, 2),
            ],
        );
        let tri_layout = VertexBufferLayout::new(
            size_of::<GizmoTriangle>() as u64,
            VertexStepMode::Instance,
            vec![
                attr(VertexFormat::Float32x4, 0, 0),
                attr(VertexFormat::Float32x4, 16, 1),
                attr(VertexFormat::Float32x4, 32, 2),
                attr(VertexFormat::Float32x4, 48, 3),
                attr(VertexFormat::Uint32x4, 64, 4),
            ],
        );

        Ok(ImmediatePipelineSet {
            segments: self.create_pipeline(gpu, key, &self.line_shader, seg_layout, "acacia.gizmos.segments")?,
            markers: self.create_pipeline(gpu, key, &self.marker_shader, marker_layout, "acacia.gizmos.markers")?,
            triangles: self.create_pipeline(gpu, key, &self.solid_shader, tri_layout, "acacia.gizmos.triangles")?,
        })
    }

    fn create_pipeline(
        &self,
        gpu: &GpuDevice,
        key: ImmediatePipelineKey,
        module: &ShaderModule,
        vertex_layout: VertexBufferLayout,
        label: &str,
    ) -> Result<RenderPipeline, GpuError> {
        let depth_compare = match key.pass_kind {
            GizmoPassKind::DepthVisible => Some(CompareFunction::LessEqual),
            GizmoPassKind::DepthOccluded => Some(CompareFunction::Greater),
            GizmoPassKind::Overlay => None,
        };
        let depth_stencil = key
            .depth_format
            .zip(depth_compare)
            .map(|(format, cmp)| DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(cmp),
                stencil: StencilState::default(),
                bias: Default::default(),
            });
        let blended = |format| {
            Some(ColorTargetState {
                format,
                blend: Some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })
        };
        let targets = [blended(key.color_format), blended(REACTIVE_FORMAT)];
        let entry_point = match (key.pass_kind, key.reactive) {
            (GizmoPassKind::DepthOccluded, true) => "fs_occluded_reactive",
            (GizmoPassKind::DepthOccluded, false) => "fs_occluded",
            (_, true) => "fs_reactive",
            (_, false) => "fs_main",
        };
        let active_targets = if key.reactive { &targets[..] } else { &targets[..1] };

        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&self.pipeline_layout),
            vertex: VertexState {
                module,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module,
                entry_point: Some(entry_point),
                targets: active_targets,
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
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

fn attr(format: VertexFormat, offset: u64, shader_location: u32) -> VertexAttribute {
    VertexAttribute {
        format,
        offset,
        shader_location,
    }
}
