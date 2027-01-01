use acacia_core::engine::ToGlam;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Resource, World, WorldTransform3D};
use acacia_gpu::api::{BindGroup, Buffer, CommandEncoder};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer};
use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, RenderTargetSettings};
use acacia_render3d::{Camera3D, render_camera_3d};
use acacia_rhi::{BufferDescriptor, BufferUsages, MemoryIntent, TextureFormat};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache, VariantKey};
use bytemuck::{Pod, Zeroable};

use crate::draw::{LineDrawLists, LineSource};
use crate::line_renderer::LineRenderer;
use crate::ribbon::LineRibbon;
use crate::trail_renderer::TrailRenderer;

/// What the vertex shader reads of the view being drawn: where it projects
/// to, and where its camera is, which `LineAlignment::View` ribbons face.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct LineViewUniform {
    view_projection: [[f32; 4]; 4],
    camera_position: [f32; 4],
}

impl LineViewUniform {
    fn from_camera(camera: &Camera3D, transform: &WorldTransform3D) -> Self {
        Self {
            view_projection: (camera.view_matrix(transform) * camera.projection_matrix())
                .to_glam()
                .to_cols_array_2d(),
            camera_position: transform.position().to_glam().extend(1.0).into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LineRenderTarget {
    pub target: Cow<'static, str>,
}

impl LineRenderTarget {
    pub fn new(target: impl Into<Cow<'static, str>>) -> Self {
        Self { target: target.into() }
    }
}

impl Default for LineRenderTarget {
    fn default() -> Self {
        Self::new("hdr")
    }
}

impl Resource for LineRenderTarget {}

/// GPU handles of one ribbon slot.
#[derive(Clone)]
struct RibbonGpuHandle {
    buffer: Buffer,
    bind_group: BindGroup,
}

/// Cached GPU slot metadata and handle for one ribbon, parameterized over
/// the handle so upload, revision and eviction decisions are tested without a
/// device.
struct RibbonSlot<H> {
    handle: H,
    revision: u64,
    capacity: u64,
    /// Whether this frame's draw lists still name the ribbon.
    seen: bool,
}

/// One ribbon the pass expands, in back-to-front order.
struct LineGpuDraw<H> {
    handle: H,
    vertex_count: u32,
}

/// Tracks per-ribbon slots and the frame's ordered draw list independently
/// of the GPU device.
struct LineRibbonCache<H> {
    ribbons: HashMap<(Entity, LineSource), RibbonSlot<H>>,
    draws: Vec<LineGpuDraw<H>>,
    /// Holds a ribbon's bytes on their way to its buffer.
    scratch: Vec<u8>,
}

impl<H> Default for LineRibbonCache<H> {
    fn default() -> Self {
        Self {
            ribbons: HashMap::new(),
            draws: Vec::new(),
            scratch: Vec::new(),
        }
    }
}

impl<H: Clone> LineRibbonCache<H> {
    fn draw_count(&self) -> usize {
        self.draws.len()
    }

    fn clear(&mut self) {
        self.ribbons.clear();
        self.draws.clear();
    }

    fn sync_world<E>(
        &mut self,
        world: &World,
        lists: Option<&LineDrawLists>,
        mut write: impl FnMut((Entity, LineSource), Option<&H>, u64, MemoryIntent, &[u8]) -> Result<(H, u64), E>,
    ) -> Result<(), E> {
        self.draws.clear();
        for slot in self.ribbons.values_mut() {
            slot.seen = false;
        }
        if let Some(lists) = lists {
            for command in &lists.transparent {
                let key = (command.entity, command.source);
                match command.source {
                    LineSource::Line => {
                        if let Some(line) = world.get_component::<LineRenderer>(command.entity) {
                            self.sync_ribbon(key, &line.state.ribbon, MemoryIntent::CpuWriteOnce, &mut write)?;
                        }
                    }
                    LineSource::Trail => {
                        if let Some(trail) = world.get_component::<TrailRenderer>(command.entity) {
                            self.sync_ribbon(key, &trail.state.ribbon, MemoryIntent::CpuWriteOften, &mut write)?;
                        }
                    }
                }
            }
        }
        self.ribbons.retain(|_, slot| slot.seen);
        Ok(())
    }

    fn sync_ribbon<E>(
        &mut self,
        key: (Entity, LineSource),
        ribbon: &LineRibbon,
        memory: MemoryIntent,
        write: &mut impl FnMut((Entity, LineSource), Option<&H>, u64, MemoryIntent, &[u8]) -> Result<(H, u64), E>,
    ) -> Result<(), E> {
        if ribbon.is_empty() {
            return Ok(());
        }
        let existing = self.ribbons.get(&key);
        if ribbon_needs_upload(existing.map(|slot| slot.revision), ribbon.revision()) {
            self.scratch.clear();
            ribbon.extend_gpu_bytes(&mut self.scratch);
            let current_capacity = existing.map_or(0, |slot| slot.capacity);
            let existing_handle = existing.map(|slot| &slot.handle);
            let (handle, capacity) = write(key, existing_handle, current_capacity, memory, &self.scratch)?;
            self.ribbons.insert(
                key,
                RibbonSlot {
                    handle,
                    revision: ribbon.revision(),
                    capacity,
                    seen: true,
                },
            );
        } else if let Some(slot) = self.ribbons.get_mut(&key) {
            slot.seen = true;
        }
        let slot = self.ribbons.get(&key).expect("the ribbon's slot was synced above");
        self.draws.push(LineGpuDraw {
            handle: slot.handle.clone(),
            vertex_count: ribbon.vertex_count(),
        });
        Ok(())
    }
}

pub struct LineGpuResources {
    pub(crate) pipeline: acacia_gpu::api::RenderPipeline,
    view_layout: acacia_gpu::api::BindGroupLayout,
    ribbon_layout: acacia_gpu::api::BindGroupLayout,
    /// The view each output hands the GPU, streamed so that an output drawn
    /// from where the one before was drawn writes nothing.
    view: StreamedBuffer,
    /// The bind group of the view the next pass draws, set per output.
    view_bind_group: Option<BindGroup>,
    cache: LineRibbonCache<RibbonGpuHandle>,
    color_format: TextureFormat,
    depth_format: TextureFormat,
    sample_count: u32,
}

impl Resource for LineGpuResources {}

impl LineGpuResources {
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        color_format: acacia_rhi::TextureFormat,
        depth_format: acacia_rhi::TextureFormat,
        sample_count: u32,
    ) -> Result<Self, ShaderError> {
        let package = shaders.package(&line_shader_key())?.clone();
        let shader = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("acacia.line.shader"),
            package: &package,
        })?;
        let view_layout = vertex_buffer_layout(gpu, "acacia.line.view_layout", acacia_rhi::BufferBindingType::Uniform)?;
        let ribbon_layout = vertex_buffer_layout(
            gpu,
            "acacia.line.ribbon_layout",
            acacia_rhi::BufferBindingType::Storage { read_only: true },
        )?;
        let pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("acacia.line.pipeline_layout"),
            bind_group_layouts: &[Some(&view_layout), Some(&ribbon_layout)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
            label: Some("acacia.line.pipeline"),
            layout: Some(&pipeline_layout),
            vertex: acacia_gpu::api::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
            },
            fragment: Some(acacia_gpu::api::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(acacia_rhi::ColorTargetState {
                    format: color_format,
                    blend: Some(alpha_blend()),
                    write_mask: acacia_rhi::ColorWrites::ALL,
                })],
                compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
            }),
            primitive: acacia_rhi::PrimitiveState::default(),
            depth_stencil: Some(line_depth_stencil_state(depth_format)),
            multisample: line_multisample_state(sample_count),
            multiview_mask: None,
            cache: None,
        })?;

        Ok(Self {
            pipeline,
            view_layout,
            ribbon_layout,
            view: StreamedBuffer::new("acacia.line.view_buffer", BufferUsages::UNIFORM),
            view_bind_group: None,
            cache: LineRibbonCache::default(),
            color_format,
            depth_format,
            sample_count,
        })
    }

    /// Ribbons the next pass draws.
    pub fn draw_count(&self) -> usize {
        self.cache.draw_count()
    }

    pub fn render(&self, pass: &mut acacia_gpu::api::RenderPass<'_>) {
        let Some((view, draws)) = render_inputs(self.view_bind_group.as_ref(), &self.cache.draws) else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view, &[]);
        for draw in draws {
            pass.set_bind_group(1, &draw.handle.bind_group, &[]);
            pass.draw(0..draw.vertex_count, 0..1);
        }
    }

    pub fn matches(
        &self,
        color_format: acacia_rhi::TextureFormat,
        depth_format: acacia_rhi::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format && self.depth_format == depth_format && self.sample_count == sample_count
    }

    /// Bring the GPU copy of every ribbon `lists` draws up to date, in one
    /// submission, and drop the copies of ribbons `lists` does not draw.
    fn upload_ribbons(
        &mut self,
        gpu: &GpuDevice,
        world: &World,
        lists: Option<&LineDrawLists>,
    ) -> Result<(), GpuError> {
        let ribbon_layout = &self.ribbon_layout;
        let mut encoder: Option<CommandEncoder> = None;
        self.cache
            .sync_world::<GpuError>(world, lists, |_key, existing, current_capacity, memory, bytes| {
                let (handle, capacity) = match grown_capacity(bytes.len() as u64, current_capacity) {
                    Some(size) => {
                        let buffer = gpu.create_buffer(&ribbon_buffer_descriptor(size, memory))?;
                        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("acacia.line.ribbon_bind_group"),
                            layout: ribbon_layout,
                            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                            entries: &[acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: buffer.as_entire_binding(),
                            }],
                        })?;
                        (RibbonGpuHandle { buffer, bind_group }, size)
                    }
                    None => (
                        existing
                            .expect("existing ribbon handle required when capacity suffices")
                            .clone(),
                        current_capacity,
                    ),
                };
                encoder
                    .get_or_insert_with(|| {
                        gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
                            label: Some("acacia.line.ribbon_upload"),
                        })
                    })
                    .write_buffer(&handle.buffer, 0, bytes);
                Ok((handle, capacity))
            })?;
        if let Some(encoder) = encoder {
            gpu.submit(encoder.finish())?;
        }
        Ok(())
    }

    /// Stream the view of the output about to be drawn. Without ribbons to
    /// draw or a camera to draw them from, the pass draws nothing.
    fn prepare_view(&mut self, gpu: &GpuDevice, view: Option<LineViewUniform>) {
        self.view_bind_group = None;
        let Some(view) = view_to_upload(self.cache.draw_count(), view) else {
            return;
        };
        let view_layout = &self.view_layout;
        match self.view.upload_bound(gpu, bytemuck::bytes_of(&view), |buffer| {
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("acacia.line.view_bind_group"),
                layout: view_layout,
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                entries: &[acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            })
        }) {
            Ok(bind_group) => self.view_bind_group = Some(bind_group),
            Err(error) => tracing::warn!(%error, "failed to upload line GPU data"),
        }
    }
}

fn render_inputs<V, D>(view: Option<V>, draws: &[D]) -> Option<(V, &[D])> {
    if draws.is_empty() {
        return None;
    }
    Some((view?, draws))
}

fn view_to_upload(draw_count: usize, view: Option<LineViewUniform>) -> Option<LineViewUniform> {
    (draw_count > 0).then_some(view).flatten()
}

fn ribbon_needs_upload(cached_revision: Option<u64>, current_revision: u64) -> bool {
    cached_revision != Some(current_revision)
}

fn ribbon_buffer_descriptor(size: u64, memory: MemoryIntent) -> BufferDescriptor {
    BufferDescriptor::labeled(
        "acacia.line.ribbon_buffer",
        size,
        BufferUsages::STORAGE.union(BufferUsages::COPY_DST),
    )
    .with_memory(memory)
}

/// The size of the buffer a ribbon of `needed` bytes moves to when its
/// buffer of `capacity` bytes cannot hold it: at least double, so a trail
/// that keeps growing reallocates rarely. `None` when it fits.
fn grown_capacity(needed: u64, capacity: u64) -> Option<u64> {
    (needed > capacity).then(|| needed.max(capacity * 2))
}

fn line_shader_key() -> VariantKey {
    VariantKey::new("line", BTreeSet::new())
}

fn ribbon_bind_group_layout_descriptor(
    label: &'static str,
    ty: acacia_rhi::BufferBindingType,
) -> acacia_rhi::BindGroupLayoutDescriptor {
    acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
        binding: 0,
        visibility: acacia_rhi::ShaderStages::VERTEX,
        ty: acacia_rhi::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }])
    .with_label(label)
}

fn line_depth_stencil_state(depth_format: TextureFormat) -> acacia_rhi::DepthStencilState {
    acacia_rhi::DepthStencilState {
        format: depth_format,
        depth_write_enabled: Some(false),
        depth_compare: Some(acacia_core::CompareFunction::LessEqual),
        stencil: acacia_rhi::StencilState::default(),
        bias: acacia_rhi::DepthBiasState::default(),
    }
}

fn line_multisample_state(sample_count: u32) -> acacia_rhi::MultisampleState {
    acacia_rhi::MultisampleState {
        count: sample_count,
        mask: !0,
        alpha_to_coverage_enabled: false,
    }
}

fn vertex_buffer_layout(
    gpu: &GpuDevice,
    label: &'static str,
    ty: acacia_rhi::BufferBindingType,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&ribbon_bind_group_layout_descriptor(label, ty))
}

fn line_pipeline_target(world: &World) -> (TextureFormat, TextureFormat, u32) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = world
        .get_resource::<LineRenderTarget>()
        .map(|target| target.clone())
        .unwrap_or_default();
    (
        line_color_format(world, &target.target),
        settings.depth_format,
        settings.sample_count(),
    )
}

fn pipeline_needs_rebuild(
    current: Option<(TextureFormat, TextureFormat, u32)>,
    target: (TextureFormat, TextureFormat, u32),
) -> bool {
    current != Some(target)
}

/// Build the line pipeline when the target formats change, then bring the
/// ribbons this frame draws to the GPU.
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
    let (color_format, depth_format, sample_count) = line_pipeline_target(world);
    let current = world
        .get_resource::<LineGpuResources>()
        .map(|resources| (resources.color_format, resources.depth_format, resources.sample_count));
    if pipeline_needs_rebuild(current, (color_format, depth_format, sample_count)) {
        match LineGpuResources::new(&gpu, &shaders, color_format, depth_format, sample_count) {
            Ok(resources) => world.insert_resource(resources),
            Err(error) => {
                tracing::error!(%error, "failed to initialize line GPU resources");
                return;
            }
        }
    }

    let mut resources = world
        .remove_resource::<LineGpuResources>()
        .expect("line GPU resources were initialized above");
    let uploaded = resources.upload_ribbons(&gpu, world, world.get_resource::<LineDrawLists>().as_deref());
    if let Err(error) = uploaded {
        // What was recorded but not submitted must be written again.
        resources.cache.clear();
        tracing::warn!(%error, "failed to upload line GPU data");
    }
    world.insert_resource(resources);
}

/// Point the line pass at the camera of the output about to be drawn, so
/// each output projects and turns `LineAlignment::View` ribbons from its
/// own camera.
pub(crate) fn prepare_line_output_view(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let view = output_view(world);
    if let Some(mut resources) = world.get_resource_mut::<LineGpuResources>() {
        resources.prepare_view(&gpu, view);
    }
}

/// The view of the output about to be drawn, from the camera drawing it.
fn output_view(world: &World) -> Option<LineViewUniform> {
    render_camera_3d(world).map(|(_, camera, transform)| LineViewUniform::from_camera(&camera, &transform))
}

pub(crate) fn line_color_format(world: &World, target: &str) -> TextureFormat {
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

fn alpha_blend() -> acacia_rhi::BlendState {
    acacia_rhi::BlendState {
        color: acacia_rhi::BlendComponent {
            src_factor: acacia_rhi::BlendFactor::SrcAlpha,
            dst_factor: acacia_rhi::BlendFactor::OneMinusSrcAlpha,
            operation: acacia_rhi::BlendOperation::Add,
        },
        alpha: acacia_rhi::BlendComponent {
            src_factor: acacia_rhi::BlendFactor::One,
            dst_factor: acacia_rhi::BlendFactor::OneMinusSrcAlpha,
            operation: acacia_rhi::BlendOperation::Add,
        },
    }
}

#[cfg(test)]
#[path = "tests/gpu/mod.rs"]
mod tests;
