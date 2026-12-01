//! Shared GPU pipelines, streamed uniform storage, and pass helpers for
//! [`separable_blur`](super::SEPARABLE_BLUR_SHADER),
//! [`color_matrix`](super::COLOR_MATRIX_SHADER), and
//! [`shadow`](super::SHADOW_SHADER).

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use acacia_core::FilterMode;
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, BufferBinding, FragmentState,
    PipelineCompilationOptions, PipelineLayout, PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor,
    Sampler, ShaderModule, ShaderModuleDescriptor, TexelCopyTextureInfo, Texture, TextureView, VertexState,
};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError, StreamedBuffer, StreamedBuffers};
use acacia_rhi::{
    AddressMode, BufferUsages, ColorWrites, MultisampleState, PrimitiveState, ShaderStages, TextureDimension,
    TextureFormat, TextureUsages,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDataLayout,
    ColorTargetState, Extent3d, Origin3d, SamplerDescriptor, TextureAspect, TextureDescriptor, TextureSampleType,
    TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderVariantCache, VariantKey};

use crate::context::{RenderPassContext, RenderResources};
use crate::graph::RenderGraph;
use crate::resource::VirtualResourceId;

use super::types::{
    COLOR_MATRIX_SHADER, ColorMatrixSpec, FilterMask, FilterMaskMode, FilterMaskResource, FilterRegion, FilterTarget,
    SEPARABLE_BLUR_SHADER, SHADOW_SHADER, SeparableBlurSpec, ShadowSpec,
};

/// Which shared filter kernel a cached pipeline executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterKind {
    SeparableBlur,
    ColorMatrix,
    Shadow,
}

impl FilterKind {
    fn label(self) -> &'static str {
        match self {
            Self::SeparableBlur => "acacia_filter_separable_blur",
            Self::ColorMatrix => "acacia_filter_color_matrix",
            Self::Shadow => "acacia_filter_shadow",
        }
    }
}

/// Triple-buffered uniform slot preserving zero uploads on unchanged frames.
#[derive(Clone)]
pub struct FilterUniformSlot {
    buffer: StreamedBuffer,
}

impl FilterUniformSlot {
    #[must_use]
    pub fn new(label: &'static str) -> Self {
        Self {
            buffer: StreamedBuffer::new(label, BufferUsages::UNIFORM),
        }
    }
}

/// Per-frame pool of [`FilterUniformSlot`]s indexed by pass ordinal.
#[derive(Clone)]
pub struct FilterUniforms {
    buffers: StreamedBuffers,
}

impl FilterUniforms {
    #[must_use]
    pub fn new(label: &'static str) -> Self {
        Self {
            buffers: StreamedBuffers::new(label, BufferUsages::UNIFORM),
        }
    }

    #[must_use]
    pub fn slot(&self, index: usize) -> FilterUniformSlot {
        FilterUniformSlot {
            buffer: self.buffers.get(index),
        }
    }
}

struct FilterGpuInner {
    device_id: GpuDeviceId,
    _default_mask_texture: Texture,
    default_mask_view: TextureView,
    linear_sampler: Sampler,
    two_tex_layout: BindGroupLayout,
    two_tex_pipeline_layout: PipelineLayout,
    shadow_layout: BindGroupLayout,
    shadow_pipeline_layout: PipelineLayout,
    blur_shader: ShaderModule,
    color_matrix_shader: ShaderModule,
    shadow_shader: ShaderModule,
    fast_pipelines: [OnceLock<(TextureFormat, u32, RenderPipeline)>; 3],
    pipelines: RwLock<HashMap<(FilterKind, TextureFormat, u32), RenderPipeline>>,
}

/// GPU shader modules, layouts, default resources, and pipeline cache for
/// the shared filter passes. Stored as an ECS [`Resource`].
#[derive(Clone)]
pub struct FilterGpu {
    inner: Arc<FilterGpuInner>,
}

impl Resource for FilterGpu {}

/// Lazily initialized handle to [`FilterGpu`] for standalone features.
#[derive(Clone, Default)]
pub struct FilterGpuCell {
    inner: Arc<Mutex<Option<FilterGpu>>>,
}

impl FilterGpuCell {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl FilterGpu {
    /// Builds shared filter GPU state when the workspace shader library includes
    /// the three shared filter shaders.
    pub fn new(gpu: &GpuDevice, shaders: &ShaderVariantCache) -> Result<Self, String> {
        let blur_shader = load_shader_module(gpu, shaders, SEPARABLE_BLUR_SHADER)?;
        let color_matrix_shader = load_shader_module(gpu, shaders, COLOR_MATRIX_SHADER)?;
        let shadow_shader = load_shader_module(gpu, shaders, SHADOW_SHADER)?;
        let (default_mask_texture, default_mask_view) = create_default_mask(gpu)?;
        let linear_sampler = gpu
            .create_sampler(&SamplerDescriptor {
                label: Some("acacia_filter_linear_sampler".into()),
                address_mode_u: AddressMode::ClampToEdge,
                address_mode_v: AddressMode::ClampToEdge,
                address_mode_w: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                mipmap_filter: FilterMode::Nearest,
                ..Default::default()
            })
            .map_err(|error| format!("create filter linear sampler: {error}"))?;

        let two_tex_layout = create_filter_bgl(gpu, "acacia_filter_two_tex_bgl", false)?;
        let two_tex_pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("acacia_filter_two_tex_pl"),
                bind_group_layouts: &[Some(&two_tex_layout)],
                immediate_size: 0,
            })
            .map_err(|error| format!("create filter two-texture pipeline layout: {error}"))?;

        let shadow_layout = create_filter_bgl(gpu, "acacia_filter_shadow_bgl", true)?;
        let shadow_pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("acacia_filter_shadow_pl"),
                bind_group_layouts: &[Some(&shadow_layout)],
                immediate_size: 0,
            })
            .map_err(|error| format!("create filter shadow pipeline layout: {error}"))?;

        Ok(Self {
            inner: Arc::new(FilterGpuInner {
                device_id: gpu.id(),
                _default_mask_texture: default_mask_texture,
                default_mask_view,
                linear_sampler,
                two_tex_layout,
                two_tex_pipeline_layout,
                shadow_layout,
                shadow_pipeline_layout,
                blur_shader,
                color_matrix_shader,
                shadow_shader,
                fast_pipelines: std::array::from_fn(|_| OnceLock::new()),
                pipelines: RwLock::new(HashMap::new()),
            }),
        })
    }

    #[must_use]
    pub fn device_id(&self) -> GpuDeviceId {
        self.inner.device_id
    }

    /// Resolves [`FilterGpu`] from `world` or lazily populates `cell`.
    pub fn resolve(
        world: Option<&World>,
        cell: &FilterGpuCell,
        gpu: &GpuDevice,
        shaders: &ShaderVariantCache,
    ) -> Result<Self, String> {
        if let Some(world) = world
            && let Some(shared) = world.get_resource::<Self>()
            && shared.device_id() == gpu.id()
        {
            return Ok((*shared).clone());
        }
        let mut guard = cell.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = guard.as_ref()
            && existing.device_id() == gpu.id()
        {
            return Ok(existing.clone());
        }
        let built = Self::new(gpu, shaders)?;
        *guard = Some(built.clone());
        Ok(built)
    }

    /// Pre-warms pipelines for all three shared filters for `(format, sample_count)`.
    pub fn warm(&self, gpu: &GpuDevice, format: TextureFormat, sample_count: u32) -> Result<(), String> {
        for kind in [FilterKind::SeparableBlur, FilterKind::ColorMatrix, FilterKind::Shadow] {
            let _ = self.pipeline(gpu, kind, format, sample_count)?;
        }
        Ok(())
    }

    /// Returns a cached pipeline for `(kind, format, sample_count)`, creating it on first use.
    pub fn pipeline(
        &self,
        gpu: &GpuDevice,
        kind: FilterKind,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<RenderPipeline, String> {
        let samples = sample_count.max(1);
        let fast = &self.inner.fast_pipelines[kind as usize];
        if let Some((cached_format, cached_samples, pipeline)) = fast.get()
            && *cached_format == format
            && *cached_samples == samples
        {
            return Ok(pipeline.clone());
        }
        let key = (kind, format, samples);
        {
            let cache = self.inner.pipelines.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(pipeline) = cache.get(&key) {
                return Ok(pipeline.clone());
            }
        }
        let (layout, module) = match kind {
            FilterKind::SeparableBlur => (&self.inner.two_tex_pipeline_layout, &self.inner.blur_shader),
            FilterKind::ColorMatrix => (&self.inner.two_tex_pipeline_layout, &self.inner.color_matrix_shader),
            FilterKind::Shadow => (&self.inner.shadow_pipeline_layout, &self.inner.shadow_shader),
        };
        let label = format!("{}_{format:?}_msaa{samples}", kind.label());
        let pipeline = gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(layout),
                vertex: VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
            .map_err(|error| format!("create filter pipeline {label}: {error}"))?;
        let mut cache = self.inner.pipelines.write().unwrap_or_else(PoisonError::into_inner);
        let pipeline = cache.entry(key).or_insert(pipeline).clone();
        let _ = fast.set((format, samples, pipeline.clone()));
        Ok(pipeline)
    }
}

/// Inserts or refreshes [`FilterGpu`] in `world` when [`GpuDevice`] and
/// [`ShaderVariantCache`] provide the shared filter shaders.
pub fn prepare_filter_gpu(world: &mut World) {
    let built = {
        let (Some(gpu), Some(shaders)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<ShaderVariantCache>(),
        ) else {
            return;
        };
        if world
            .get_resource::<FilterGpu>()
            .is_some_and(|filters| filters.device_id() == gpu.id())
        {
            return;
        }
        let library = shaders.library();
        let has_all = [SEPARABLE_BLUR_SHADER, COLOR_MATRIX_SHADER, SHADOW_SHADER]
            .iter()
            .all(|name| library.package(&VariantKey::new(*name, BTreeSet::new())).is_ok());
        if !has_all {
            return;
        }
        FilterGpu::new(&gpu, &shaders)
    };
    match built {
        Ok(filters) => world.insert_resource(filters),
        Err(error) => tracing::warn!("shared filter pipeline preparation skipped: {error}"),
    }
}

/// Records one separable Gaussian blur pass into an active render pass.
#[allow(clippy::too_many_arguments)]
pub fn record_separable_blur(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &SeparableBlurSpec,
) -> Result<(), String> {
    let (mask_view, mask_uv, mask_mode) = resolve_mask(filters, mask);
    let payload = spec.to_uniform(mask_uv, mask_mode);
    record_two_tex_filter(
        ctx,
        gpu,
        filters,
        uniform,
        FilterKind::SeparableBlur,
        target_format,
        sample_count,
        source,
        mask_view,
        &spec.region,
        bytemuck::bytes_of(&payload),
    )
}

/// Records one color-matrix pass into an active render pass.
#[allow(clippy::too_many_arguments)]
pub fn record_color_matrix(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &ColorMatrixSpec,
) -> Result<(), String> {
    let (mask_view, mask_uv, mask_mode) = resolve_mask(filters, mask);
    let payload = spec.to_uniform(mask_uv, mask_mode);
    record_two_tex_filter(
        ctx,
        gpu,
        filters,
        uniform,
        FilterKind::ColorMatrix,
        target_format,
        sample_count,
        source,
        mask_view,
        &spec.region,
        bytemuck::bytes_of(&payload),
    )
}

/// Records one blurred drop-shadow pass into an active render pass.
#[allow(clippy::too_many_arguments)]
pub fn record_shadow(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    above: &TextureView,
    shadow: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &ShadowSpec,
) -> Result<(), String> {
    if is_empty_scissor(&spec.region) {
        return Ok(());
    }
    let (mask_view, mask_uv, mask_mode) = resolve_mask(filters, mask);
    let payload = spec.to_uniform(mask_uv, mask_mode);
    let bytes = bytemuck::bytes_of(&payload);
    let pipeline = filters.pipeline(gpu, FilterKind::Shadow, target_format, sample_count)?;
    let uniform_buffer = upload_slot(ctx, gpu, uniform, bytes)?;
    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some("acacia_filter_shadow_bg"),
            layout: &filters.inner.shadow_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(above),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(shadow),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(mask_view),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(&filters.inner.linear_sampler),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &uniform_buffer,
                        offset: 0,
                        size: {
                            let size = bytes.len() as u64;
                            (size > 0).then_some(size)
                        },
                    }),
                },
            ],
        })
        .map_err(|error| format!("create shadow filter bind group: {error}"))?;
    draw_filter_quad(ctx, &pipeline, &bind_group, &spec.region);
    Ok(())
}

/// Adds a [`RenderGraph`] pass running [`record_separable_blur`].
pub fn add_separable_blur_pass(
    graph: &mut RenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: SeparableBlurSpec,
    uniform: FilterUniformSlot,
) {
    add_two_tex_filter_pass(
        graph,
        pass_name,
        source_name,
        target,
        mask,
        uniform,
        move |ctx, gpu, filters, slot, format, source, mask| {
            record_separable_blur(ctx, gpu, filters, slot, format, 1, source, mask, &spec)
        },
    );
}

/// Adds a [`RenderGraph`] pass running [`record_color_matrix`].
pub fn add_color_matrix_pass(
    graph: &mut RenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: ColorMatrixSpec,
    uniform: FilterUniformSlot,
) {
    add_two_tex_filter_pass(
        graph,
        pass_name,
        source_name,
        target,
        mask,
        uniform,
        move |ctx, gpu, filters, slot, format, source, mask| {
            record_color_matrix(ctx, gpu, filters, slot, format, 1, source, mask, &spec)
        },
    );
}

#[allow(clippy::type_complexity)]
fn add_two_tex_filter_pass(
    graph: &mut RenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    uniform: FilterUniformSlot,
    record: impl Fn(
        &mut RenderPassContext<'_>,
        &GpuDevice,
        &FilterGpu,
        &FilterUniformSlot,
        TextureFormat,
        &TextureView,
        Option<FilterMask<'_>>,
    ) -> Result<(), String>
    + Send
    + Sync
    + 'static,
) {
    let cell = FilterGpuCell::new();
    let label = pass_name.to_owned();
    let source = source_name.to_owned();
    let target_format = target.format();
    graph.add_pass(pass_name, move |b| {
        b.read(&source);
        if let Some(mask_res) = &mask {
            b.read(&mask_res.name);
        }
        declare_filter_target(b, &target);
        b.set_execute_with_world(move |ctx, world, res| {
            let Some(source_view) = graph_texture_view(res, &source) else {
                tracing::warn!("{label}: source texture `{source}` unavailable");
                return;
            };
            let mask_view = mask.as_ref().and_then(|m| graph_texture_view(res, &m.name));
            if mask.is_some() && mask_view.is_none() {
                tracing::warn!("{label}: mask texture unavailable");
                return;
            }
            let Some(filters) = resolve_world_filters(world, &cell, res.gpu) else {
                return;
            };
            let mask_ref = mask.as_ref().zip(mask_view).map(|(m, view)| FilterMask {
                view,
                uv_bounds: m.uv_bounds,
                mode: m.mode,
            });
            if let Err(error) = record(ctx, res.gpu, &filters, &uniform, target_format, source_view, mask_ref) {
                tracing::warn!("{label} failed: {error}");
            }
        });
    });
}

/// Adds a [`RenderGraph`] pass running [`record_shadow`].
#[allow(clippy::too_many_arguments)]
pub fn add_shadow_pass(
    graph: &mut RenderGraph,
    pass_name: &str,
    above_name: &str,
    shadow_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: ShadowSpec,
    uniform: FilterUniformSlot,
) {
    let cell = FilterGpuCell::new();
    let label = pass_name.to_owned();
    let above = above_name.to_owned();
    let shadow = shadow_name.to_owned();
    let target_format = target.format();
    graph.add_pass(pass_name, move |b| {
        b.read(&above);
        b.read(&shadow);
        if let Some(mask_res) = &mask {
            b.read(&mask_res.name);
        }
        declare_filter_target(b, &target);
        b.set_execute_with_world(move |ctx, world, res| {
            let (Some(above_view), Some(shadow_view)) =
                (graph_texture_view(res, &above), graph_texture_view(res, &shadow))
            else {
                tracing::warn!("{label}: shadow source textures unavailable");
                return;
            };
            let mask_view = mask.as_ref().and_then(|m| graph_texture_view(res, &m.name));
            if mask.is_some() && mask_view.is_none() {
                tracing::warn!("{label}: mask texture unavailable");
                return;
            }
            let Some(filters) = resolve_world_filters(world, &cell, res.gpu) else {
                return;
            };
            let mask_ref = mask.as_ref().zip(mask_view).map(|(m, view)| FilterMask {
                view,
                uv_bounds: m.uv_bounds,
                mode: m.mode,
            });
            if let Err(error) = record_shadow(
                ctx,
                res.gpu,
                &filters,
                &uniform,
                target_format,
                1,
                above_view,
                shadow_view,
                mask_ref,
                &spec,
            ) {
                tracing::warn!("{label} failed: {error}");
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn record_two_tex_filter(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    kind: FilterKind,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: &TextureView,
    region: &FilterRegion,
    bytes: &[u8],
) -> Result<(), String> {
    if is_empty_scissor(region) {
        return Ok(());
    }
    let pipeline = filters.pipeline(gpu, kind, target_format, sample_count)?;
    let uniform_buffer = upload_slot(ctx, gpu, uniform, bytes)?;
    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            label: Some(kind.label()),
            layout: &filters.inner.two_tex_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(source),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(mask),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&filters.inner.linear_sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &uniform_buffer,
                        offset: 0,
                        size: {
                            let size = bytes.len() as u64;
                            (size > 0).then_some(size)
                        },
                    }),
                },
            ],
        })
        .map_err(|error| format!("create {} bind group: {error}", kind.label()))?;
    draw_filter_quad(ctx, &pipeline, &bind_group, region);
    Ok(())
}

fn draw_filter_quad(
    ctx: &mut RenderPassContext<'_>,
    pipeline: &RenderPipeline,
    bind_group: &acacia_gpu::api::BindGroup,
    region: &FilterRegion,
) {
    let pass = ctx.pass();
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    if let Some([x, y, w, h]) = region.viewport {
        pass.set_viewport(x, y, w, h, 0.0, 1.0);
    }
    if let Some([x, y, w, h]) = region.scissor {
        pass.set_scissor_rect(x, y, w, h);
    }
    pass.draw(0..6, 0..1);
}

fn is_empty_scissor(region: &FilterRegion) -> bool {
    matches!(region.scissor, Some([_, _, w, h]) if w == 0 || h == 0)
}

fn resolve_mask<'a>(
    filters: &'a FilterGpu,
    mask: Option<FilterMask<'a>>,
) -> (&'a TextureView, [f32; 4], FilterMaskMode) {
    match mask {
        Some(mask) => (mask.view, mask.uv_bounds, mask.mode),
        None => (
            &filters.inner.default_mask_view,
            [0.0, 0.0, 1.0, 1.0],
            FilterMaskMode::None,
        ),
    }
}

fn upload_slot(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    uniform: &FilterUniformSlot,
    bytes: &[u8],
) -> Result<acacia_gpu::api::Buffer, String> {
    uniform
        .buffer
        .write(gpu, bytes, |buffer, slice| ctx.write_buffer(buffer, 0, slice))
        .map_err(|error: GpuError| format!("upload filter uniforms: {error}"))
}

fn declare_filter_target(b: &mut crate::builder::PassBuilder<'_>, target: &FilterTarget) {
    match target {
        FilterTarget::ColorMatching { name, format, matching } => {
            b.write_color_matching(name, *format, matching);
        }
        FilterTarget::Color { name, format } => {
            b.write_color(name, *format);
        }
        FilterTarget::Existing { name, .. } => {
            b.write_to(name);
        }
    }
}

fn graph_texture_view<'a>(res: &'a RenderResources<'_>, name: &str) -> Option<&'a TextureView> {
    let id: VirtualResourceId = *res.resource_names.get(name)?;
    let handle = res.allocations.texture_handle(id)?;
    res.textures.view(handle).ok()
}

fn resolve_world_filters(world: &World, cell: &FilterGpuCell, gpu: &GpuDevice) -> Option<FilterGpu> {
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        tracing::warn!("shared filter pass requires ShaderVariantCache");
        return None;
    };
    match FilterGpu::resolve(Some(world), cell, gpu, &shaders) {
        Ok(filters) => Some(filters),
        Err(error) => {
            tracing::warn!("shared filter shaders unavailable: {error}");
            None
        }
    }
}

fn load_shader_module(gpu: &GpuDevice, shaders: &ShaderVariantCache, name: &str) -> Result<ShaderModule, String> {
    let library = shaders.library();
    let package = library
        .package(&VariantKey::new(name, BTreeSet::new()))
        .map_err(|error| format!("missing baked filter shader `{name}`: {error}"))?;
    gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package,
    })
    .map_err(|error| format!("create filter shader module `{name}`: {error}"))
}

fn create_default_mask(gpu: &GpuDevice) -> Result<(Texture, TextureView), String> {
    let texture = gpu
        .create_texture(
            &TextureDescriptor::new(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("acacia_filter_default_mask"),
        )
        .map_err(|error| format!("create default filter mask texture: {error}"))?;
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &[255, 255, 255, 255],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )
    .map_err(|error| format!("upload default filter mask texture: {error}"))?;
    let view = texture.create_view(&TextureViewDescriptor::default());
    Ok((texture, view))
}

fn create_filter_bgl(gpu: &GpuDevice, label: &str, with_shadow_tex: bool) -> Result<BindGroupLayout, String> {
    let tex_entry = |binding| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let (sampler_binding, uniform_binding) = if with_shadow_tex { (3, 4) } else { (2, 3) };
    let mut entries = vec![tex_entry(0), tex_entry(1)];
    if with_shadow_tex {
        entries.push(tex_entry(2));
    }
    entries.push(BindGroupLayoutEntry {
        binding: sampler_binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
        count: None,
    });
    entries.push(BindGroupLayoutEntry {
        binding: uniform_binding,
        visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    });
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries.to_vec()).with_label(label))
        .map_err(|error| format!("create filter bind group layout `{label}`: {error}"))
}
