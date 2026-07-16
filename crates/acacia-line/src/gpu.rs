use std::borrow::Cow;
use std::mem::size_of;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{GlobalTransform3D, Resource, World};
use acacia_gpu::GpuDevice;
use acacia_render::{
    Camera3D, CurrentRenderCamera, FrameTarget, RenderTargetSettings, FRAME_TARGET_GRAPH_OUTPUT,
};
use bytemuck::{Pod, Zeroable};

use crate::draw::LineDrawLists;
use crate::mesh_gen::RibbonVertex;

const INITIAL_VERTEX_CAPACITY: usize = 4;
const INITIAL_INDEX_CAPACITY: usize = 6;

const LINE_SHADER: &str = r#"
struct ViewUniform {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> view: ViewUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.position = view.view_projection * vec4<f32>(input.position, 1.0);
    output.uv = input.uv;
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LineViewUniform {
    view_projection: [[f32; 4]; 4],
}

impl LineViewUniform {
    fn from_camera(camera: &Camera3D, transform: &GlobalTransform3D) -> Self {
        Self {
            view_projection: (camera.projection_matrix() * camera.view_matrix(transform))
                .to_cols_array_2d(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LineRenderTarget {
    pub target: Cow<'static, str>,
}

impl LineRenderTarget {
    pub fn new(target: impl Into<Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

impl Default for LineRenderTarget {
    fn default() -> Self {
        Self::new("hdr")
    }
}

impl Resource for LineRenderTarget {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineGpuDraw {
    pub entity: Entity,
    pub index_start: u32,
    pub index_count: u32,
}

#[derive(Debug, Default)]
struct LineGpuUpload {
    vertices: Vec<RibbonVertex>,
    indices: Vec<u32>,
    draws: Vec<LineGpuDraw>,
}

pub struct LineGpuResources {
    pub(crate) pipeline: wgpu::RenderPipeline,
    pub(crate) view_bind_group: wgpu::BindGroup,
    pub(crate) vertex_buffer: wgpu::Buffer,
    pub(crate) index_buffer: wgpu::Buffer,
    pub(crate) draws: Vec<LineGpuDraw>,
    view_buffer: wgpu::Buffer,
    vertex_capacity: usize,
    index_capacity: usize,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    sample_count: u32,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for LineGpuResources {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for LineGpuResources {}

impl Resource for LineGpuResources {}

impl LineGpuResources {
    pub fn new(
        gpu: &GpuDevice,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let device = gpu.device();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("acacia.line.shader"),
            source: wgpu::ShaderSource::Wgsl(LINE_SHADER.into()),
        });
        let view_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("acacia.line.view_layout"),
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
            label: Some("acacia.line.pipeline_layout"),
            bind_group_layouts: &[&view_layout],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("acacia.line.pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[ribbon_vertex_layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(alpha_blend()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        let view_buffer = create_buffer(
            device,
            "acacia.line.view_buffer",
            size_of::<LineViewUniform>(),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.line.view_bind_group"),
            layout: &view_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: view_buffer.as_entire_binding(),
            }],
        });
        let vertex_buffer = create_vertex_buffer(device, INITIAL_VERTEX_CAPACITY);
        let index_buffer = create_index_buffer(device, INITIAL_INDEX_CAPACITY);

        Self {
            pipeline,
            view_bind_group,
            vertex_buffer,
            index_buffer,
            draws: Vec::new(),
            view_buffer,
            vertex_capacity: INITIAL_VERTEX_CAPACITY,
            index_capacity: INITIAL_INDEX_CAPACITY,
            color_format,
            depth_format,
            sample_count,
        }
    }

    pub fn draw_count(&self) -> usize {
        self.draws.len()
    }

    pub fn render<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        if self.draws.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.view_bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        for draw in &self.draws {
            let index_end = draw.index_start + draw.index_count;
            pass.draw_indexed(draw.index_start..index_end, 0, 0..1);
        }
    }

    pub fn matches(
        &self,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }

    fn upload(&mut self, gpu: &GpuDevice, upload: LineGpuUpload, view: LineViewUniform) {
        self.ensure_capacity(gpu.device(), upload.vertices.len(), upload.indices.len());
        gpu.queue()
            .write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view));
        if !upload.vertices.is_empty() {
            gpu.queue().write_buffer(
                &self.vertex_buffer,
                0,
                bytemuck::cast_slice(&upload.vertices),
            );
        }
        if !upload.indices.is_empty() {
            gpu.queue()
                .write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(&upload.indices));
        }
        self.draws = upload.draws;
    }

    fn clear_draws(&mut self) {
        self.draws.clear();
    }

    fn ensure_capacity(&mut self, device: &wgpu::Device, vertices: usize, indices: usize) {
        if vertices > self.vertex_capacity {
            self.vertex_capacity = vertices.next_power_of_two();
            self.vertex_buffer = create_vertex_buffer(device, self.vertex_capacity);
        }
        if indices > self.index_capacity {
            self.index_capacity = indices.next_power_of_two();
            self.index_buffer = create_index_buffer(device, self.index_capacity);
        }
    }
}

pub fn prepare_line_gpu_resources(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let target = world
        .get_resource::<LineRenderTarget>()
        .cloned()
        .unwrap_or_default();
    let color_format = line_color_format(world, &target.target);
    let sample_count = settings.valid_sample_count();

    let rebuild = world
        .get_resource::<LineGpuResources>()
        .map(|resources| !resources.matches(color_format, settings.depth_format, sample_count))
        .unwrap_or(true);
    if rebuild {
        let resources =
            LineGpuResources::new(gpu, color_format, settings.depth_format, sample_count);
        world.insert_resource(resources);
    }

    let Some((camera, transform)) = active_camera(world) else {
        world.resource_mut::<LineGpuResources>().clear_draws();
        return;
    };
    let upload = world
        .get_resource::<LineDrawLists>()
        .map(build_gpu_upload)
        .unwrap_or_default();
    let view = LineViewUniform::from_camera(&camera, &transform);
    let mut resources = world
        .remove_resource::<LineGpuResources>()
        .expect("line GPU resources were initialized above");
    let gpu = world
        .get_resource::<GpuDevice>()
        .expect("GPU device was checked above");
    resources.upload(gpu, upload, view);
    world.insert_resource(resources);
}

fn build_gpu_upload(lists: &LineDrawLists) -> LineGpuUpload {
    let mut upload = LineGpuUpload::default();
    for command in &lists.transparent {
        if command.vertices.is_empty() || command.indices.is_empty() {
            continue;
        }
        if command
            .indices
            .iter()
            .any(|index| *index as usize >= command.vertices.len())
        {
            continue;
        }
        let Ok(vertex_base) = u32::try_from(upload.vertices.len()) else {
            break;
        };
        let Ok(index_start) = u32::try_from(upload.indices.len()) else {
            break;
        };
        let Ok(index_count) = u32::try_from(command.indices.len()) else {
            continue;
        };
        if command
            .indices
            .iter()
            .any(|index| vertex_base.checked_add(*index).is_none())
        {
            break;
        }

        upload.vertices.extend_from_slice(&command.vertices);
        upload
            .indices
            .extend(command.indices.iter().map(|index| vertex_base + *index));
        upload.draws.push(LineGpuDraw {
            entity: command.entity,
            index_start,
            index_count,
        });
    }
    upload
}

fn active_camera(world: &World) -> Option<(Camera3D, GlobalTransform3D)> {
    if let Some(entity) = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|current| current.entity)
    {
        if let (Some(camera), Some(transform)) = (
            world.get_component::<Camera3D>(entity),
            world.get_component::<GlobalTransform3D>(entity),
        ) {
            if camera.enabled {
                return Some((camera.clone(), *transform));
            }
        }
    }

    let camera_id = ComponentTypeId::of::<Camera3D>();
    let transform_id = ComponentTypeId::of::<GlobalTransform3D>();
    let mut active: Option<(Camera3D, GlobalTransform3D)> = None;
    for table in world.archetypes().tables_iter() {
        if !table.has_component(camera_id) || !table.has_component(transform_id) {
            continue;
        }
        for &entity in table.entities() {
            let Some(camera) = world.get_component::<Camera3D>(entity) else {
                continue;
            };
            let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            if !camera.enabled {
                continue;
            }
            if active
                .as_ref()
                .is_none_or(|(current, _)| camera.priority > current.priority)
            {
                active = Some((camera.clone(), *transform));
            }
        }
    }
    active
}

pub(crate) fn line_color_format(world: &World, target: &str) -> wgpu::TextureFormat {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    if target == FRAME_TARGET_GRAPH_OUTPUT {
        world
            .get_resource::<FrameTarget>()
            .map(|frame| frame.format)
            .unwrap_or(settings.hdr_format)
    } else {
        settings.hdr_format
    }
}

fn alpha_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn ribbon_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
        3 => Float32x4
    ];
    wgpu::VertexBufferLayout {
        array_stride: size_of::<RibbonVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn create_vertex_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    create_buffer(
        device,
        "acacia.line.vertex_buffer",
        capacity * size_of::<RibbonVertex>(),
        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
    )
}

fn create_index_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    create_buffer(
        device,
        "acacia.line.index_buffer",
        capacity * size_of::<u32>(),
        wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
    )
}

fn create_buffer(
    device: &wgpu::Device,
    label: &'static str,
    size: usize,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(4) as u64,
        usage,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests;
