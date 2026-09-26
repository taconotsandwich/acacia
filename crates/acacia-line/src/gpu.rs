use std::borrow::Cow;
use std::collections::BTreeSet;
use std::mem::size_of;
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{GlobalTransform3D, IncludeInactive, Resource, World};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::{
    scene_referred_scale, FrameTarget, RenderTargetSettings, FRAME_TARGET_GRAPH_OUTPUT,
};
use acacia_render3d::Camera3D;
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use bytemuck::{Pod, Zeroable};

use crate::draw::LineDrawLists;
use crate::mesh_gen::RibbonVertex;

const INITIAL_VERTEX_CAPACITY: usize = 4;
const INITIAL_INDEX_CAPACITY: usize = 6;

#[cfg(feature = "shader-authoring")]
pub(crate) const LINE_SHADER: &str = r#"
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
    pub(crate) pipeline: acacia_gpu::api::RenderPipeline,
    pub(crate) view_bind_group: acacia_gpu::api::BindGroup,
    pub(crate) vertex_buffer: acacia_gpu::api::Buffer,
    pub(crate) index_buffer: acacia_gpu::api::Buffer,
    pub(crate) draws: Vec<LineGpuDraw>,
    view_buffer: acacia_gpu::api::Buffer,
    vertex_capacity: usize,
    index_capacity: usize,
    color_format: acacia_gpu::api::TextureFormat,
    depth_format: acacia_gpu::api::TextureFormat,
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
        shaders: &ShaderLibrary,
        color_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> Result<Self, ShaderError> {
        let package = shaders
            .package(&VariantKey::new("line", BTreeSet::new()))?
            .clone();
        let shader = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("acacia.line.shader"),
            package: &package,
        })?;
        let view_layout =
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("acacia.line.view_layout"),
                entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_gpu::api::ShaderStages::VERTEX,
                    ty: acacia_gpu::api::BindingType::Buffer {
                        ty: acacia_gpu::api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })?;
        let pipeline_layout =
            gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("acacia.line.pipeline_layout"),
                bind_group_layouts: &[Some(&view_layout)],
                immediate_size: 0,
            })?;
        let pipeline = gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some("acacia.line.pipeline"),
            layout: Some(&pipeline_layout),
            vertex: acacia_gpu::api::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[ribbon_vertex_layout()],
                compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(acacia_gpu::api::ColorTargetState {
                    format: color_format,
                    blend: Some(alpha_blend()),
                    write_mask: acacia_gpu::api::ColorWrites::ALL,
                })],
                compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
            }),
            primitive: acacia_gpu::api::PrimitiveState {
                topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(acacia_gpu::api::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(acacia_gpu::api::CompareFunction::LessEqual),
                stencil: acacia_gpu::api::StencilState::default(),
                bias: acacia_gpu::api::DepthBiasState::default(),
            }),
            multisample: acacia_gpu::api::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })?;
        let view_buffer = create_buffer(
            gpu,
            "acacia.line.view_buffer",
            size_of::<LineViewUniform>(),
            acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
        )?;
        let view_bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.line.view_bind_group"),
            layout: &view_layout,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: view_buffer.as_entire_binding(),
            }],
        })?;
        let vertex_buffer = create_vertex_buffer(gpu, INITIAL_VERTEX_CAPACITY)?;
        let index_buffer = create_index_buffer(gpu, INITIAL_INDEX_CAPACITY)?;

        Ok(Self {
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
        })
    }

    pub fn draw_count(&self) -> usize {
        self.draws.len()
    }

    pub fn upload_draw_lists(
        &mut self,
        gpu: &GpuDevice,
        draw_lists: &LineDrawLists,
        camera: &Camera3D,
        transform: &GlobalTransform3D,
    ) -> Result<(), GpuError> {
        self.upload(
            gpu,
            build_gpu_upload(draw_lists, camera.exposure.exposure_multiplier()),
            LineViewUniform::from_camera(camera, transform),
        )
    }

    pub fn render(&self, pass: &mut acacia_gpu::api::RenderPass<'_>) {
        if self.draws.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.view_bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(
            self.index_buffer.slice(..),
            acacia_gpu::api::IndexFormat::Uint32,
        );
        for draw in &self.draws {
            let index_end = draw.index_start + draw.index_count;
            pass.draw_indexed(draw.index_start..index_end, 0, 0..1);
        }
    }

    pub fn matches(
        &self,
        color_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }

    fn upload(
        &mut self,
        gpu: &GpuDevice,
        upload: LineGpuUpload,
        view: LineViewUniform,
    ) -> Result<(), GpuError> {
        self.ensure_capacity(gpu, upload.vertices.len(), upload.indices.len())?;
        gpu.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view))?;
        if !upload.vertices.is_empty() {
            gpu.write_buffer(
                &self.vertex_buffer,
                0,
                bytemuck::cast_slice(&upload.vertices),
            )?;
        }
        if !upload.indices.is_empty() {
            gpu.write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(&upload.indices))?;
        }
        self.draws = upload.draws;
        Ok(())
    }

    fn clear_draws(&mut self) {
        self.draws.clear();
    }

    fn ensure_capacity(
        &mut self,
        gpu: &GpuDevice,
        vertices: usize,
        indices: usize,
    ) -> Result<(), GpuError> {
        if vertices > self.vertex_capacity {
            self.vertex_capacity = vertices.next_power_of_two();
            self.vertex_buffer = create_vertex_buffer(gpu, self.vertex_capacity)?;
        }
        if indices > self.index_capacity {
            self.index_capacity = indices.next_power_of_two();
            self.index_buffer = create_index_buffer(gpu, self.index_capacity)?;
        }
        Ok(())
    }
}

pub fn prepare_line_gpu_resources(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = world
        .get_resource::<LineRenderTarget>()
        .map(|target| target.clone())
        .unwrap_or_default();
    let color_format = line_color_format(world, &target.target);
    let sample_count = settings.sample_count();

    let rebuild = world
        .get_resource::<LineGpuResources>()
        .map(|resources| !resources.matches(color_format, settings.depth_format, sample_count))
        .unwrap_or(true);
    if rebuild {
        match LineGpuResources::new(
            &gpu,
            &shaders,
            color_format,
            settings.depth_format,
            sample_count,
        ) {
            Ok(resources) => world.insert_resource(resources),
            Err(error) => {
                tracing::error!(%error, "failed to initialize line GPU resources");
                return;
            }
        }
    }

    let Some((camera, transform)) = active_camera(world) else {
        world.resource_mut::<LineGpuResources>().clear_draws();
        return;
    };
    let upload = world
        .get_resource::<LineDrawLists>()
        .map(|draw_lists| build_gpu_upload(&draw_lists, camera.exposure.exposure_multiplier()))
        .unwrap_or_default();
    let mut resources = world
        .remove_resource::<LineGpuResources>()
        .expect("line GPU resources were initialized above");
    if let Err(error) = resources.upload(
        &gpu,
        upload,
        LineViewUniform::from_camera(&camera, &transform),
    ) {
        tracing::warn!(%error, "failed to upload line GPU data");
    }
    world.insert_resource(resources);
}

fn build_gpu_upload(lists: &LineDrawLists, exposure_multiplier: f32) -> LineGpuUpload {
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
    compensate_rgb_for_exposure(&mut upload.vertices, exposure_multiplier);
    upload
}

fn compensate_rgb_for_exposure(vertices: &mut [RibbonVertex], exposure_multiplier: f32) {
    let scale = scene_referred_scale(exposure_multiplier);
    if scale == 1.0 {
        return;
    }

    for vertex in vertices {
        for component in &mut vertex.color[..3] {
            *component *= scale;
        }
    }
}

fn active_camera(world: &World) -> Option<(Camera3D, GlobalTransform3D)> {
    let camera_id = ComponentTypeId::of::<Camera3D>();
    let transform_id = ComponentTypeId::of::<GlobalTransform3D>();
    let mut active: Option<(Camera3D, GlobalTransform3D)> = None;
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(camera_id) || !table.has_component(transform_id) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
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

pub(crate) fn line_color_format(world: &World, target: &str) -> acacia_gpu::api::TextureFormat {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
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

fn alpha_blend() -> acacia_gpu::api::BlendState {
    acacia_gpu::api::BlendState {
        color: acacia_gpu::api::BlendComponent {
            src_factor: acacia_gpu::api::BlendFactor::SrcAlpha,
            dst_factor: acacia_gpu::api::BlendFactor::OneMinusSrcAlpha,
            operation: acacia_gpu::api::BlendOperation::Add,
        },
        alpha: acacia_gpu::api::BlendComponent {
            src_factor: acacia_gpu::api::BlendFactor::One,
            dst_factor: acacia_gpu::api::BlendFactor::OneMinusSrcAlpha,
            operation: acacia_gpu::api::BlendOperation::Add,
        },
    }
}

fn ribbon_vertex_layout() -> acacia_gpu::api::VertexBufferLayout<'static> {
    const ATTRIBUTES: [acacia_gpu::api::VertexAttribute; 4] = [
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x2,
            offset: 24,
            shader_location: 2,
        },
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x4,
            offset: 32,
            shader_location: 3,
        },
    ];
    acacia_gpu::api::VertexBufferLayout {
        array_stride: size_of::<RibbonVertex>() as u64,
        step_mode: acacia_gpu::api::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn create_vertex_buffer(
    gpu: &GpuDevice,
    capacity: usize,
) -> Result<acacia_gpu::api::Buffer, GpuError> {
    create_buffer(
        gpu,
        "acacia.line.vertex_buffer",
        capacity * size_of::<RibbonVertex>(),
        acacia_gpu::api::BufferUsages::VERTEX | acacia_gpu::api::BufferUsages::COPY_DST,
    )
}

fn create_index_buffer(
    gpu: &GpuDevice,
    capacity: usize,
) -> Result<acacia_gpu::api::Buffer, GpuError> {
    create_buffer(
        gpu,
        "acacia.line.index_buffer",
        capacity * size_of::<u32>(),
        acacia_gpu::api::BufferUsages::INDEX | acacia_gpu::api::BufferUsages::COPY_DST,
    )
}

fn create_buffer(
    gpu: &GpuDevice,
    label: &'static str,
    size: usize,
    usage: acacia_gpu::api::BufferUsages,
) -> Result<acacia_gpu::api::Buffer, GpuError> {
    gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
        label: Some(label),
        size: size.max(4) as u64,
        usage,
    })
}

#[cfg(test)]
#[path = "tests/gpu/mod.rs"]
mod tests;
