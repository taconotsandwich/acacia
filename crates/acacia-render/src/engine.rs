//! Engine-facing render graph access, execution hooks, viewport math, authoring
//! conversions, GPU sampler descriptors, and validated writes for [`TextRenderer`].

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::World;
use acacia_gpu::{ComputeKernel, GpuError, GpuTextureId};
use acacia_rhi::{BufferUsages, PrimitiveTopology as RhiPrimitiveTopology};

use crate::camera::{CameraRef, CameraViewport, CameraViewportPixels};
use crate::color_vision::ColorVisionError;
use crate::error::RenderGraphError;
use crate::feature::RenderingPath;
use crate::graphics::GraphicsError;
use crate::material::{MaterialInstance, MaterialInstanceTexture, MaterialShader, TextureSampler};
use crate::render_graph::{
    ComputeDispatchDesc, GraphBufferUsage, PrimitiveTopology, RenderBufferHandle, RenderGraph, RenderGraphContext,
    RenderSortCriteria, RenderTextureHandle,
};
use crate::world_text::{TextRenderer, TextRendererError};

pub use crate::allocator::{PhysicalResource, ResourceAllocations};
pub use crate::builder::PassBuilder;
pub use crate::camera_overrides::{
    CameraOverrideFeatureCache, CameraRenderOverridesWriteError, CurrentCameraRenderOverrides, apply_clear_all,
    apply_clear_feature_enabled, apply_clear_feature_setting, apply_set_feature_enabled, apply_set_feature_setting,
    camera_render_overrides_bit_eq, check_feature_id, check_setting_key, check_setting_value,
    current_camera_render_overrides, setting_value_from_binary_value, setting_value_kind_from_u8,
    setting_value_kind_to_u8, setting_value_to_binary_value,
};
pub use crate::color_vision::{
    apply_set_color_vision_deficiency, apply_set_color_vision_mode, apply_set_color_vision_strength,
    check_set_color_vision_strength,
};
pub use crate::compile::{CompiledGraph, ResourceLifetime};
pub use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
pub use crate::culling::{
    KindCuller, culling_results_contains_index, culling_results_from_raw, culling_results_from_visible,
};
pub use crate::driver::output::{OutputUpscale, OutputUpscaleFilter};
pub use crate::feature::NativeRenderFeature;
pub use crate::graph::RhiRenderGraph;
pub use crate::graphics::{
    apply_set_brightness, apply_set_msaa_sample_count, apply_set_render_scale, check_set_brightness,
    check_set_render_scale, graphics_device_limits_from_rhi, msaa_sample_count_from_u32,
};
pub use crate::graphics_blit::{
    GraphicsBlitQueue, PendingGraphicsBlit, blit_texture_to_runtime_render_texture, execute_graphics_blits_system,
};
/// Imported image texture asset type re-exported for engine crates that cannot
/// depend on `acacia-image` directly.
pub type ImageTexture = acacia_image::Texture;
pub use crate::pass::{MultiviewConfig, PassDescriptor, PassId, PassKind, StencilPassConfig};
pub use crate::pipeline_events::{
    RenderPipelineEventCallback, clear_render_pipeline_event_host, emit_render_pipeline_event,
    install_render_pipeline_event_host, render_pipeline_event_kind_from_u8,
};
pub use crate::render_graph::{
    PassGlobals, PassKeywords, RenderGraphBlitInvocation, RenderGraphCompositeBlitBackend,
    RenderGraphCompositeBlitHook, RenderGraphComputeBackend, RenderGraphComputeBridge, RenderGraphComputeInvocation,
    RenderGraphContextDesc, RenderGraphDrawMeshInvocation, RenderGraphMaterialExecutor,
    RenderGraphMaterialExecutorBackend, RenderGraphRendererListInvocation,
};
pub use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};
pub use crate::screen_capture::drain_dropped_readbacks_system;
pub use crate::script_feature::{HostRenderFeatureDesc, register_host_render_feature_with_desc};
pub use crate::timestamp_frame::{GpuPassRecorder, profile_gpu_submission};

/// Construct a [`CameraRef`] without checking whether `entity` carries a
/// camera component. Only engine code that has already validated the entity
/// (or is decoding an authored scene) calls this.
pub const fn camera_ref_from_entity_unchecked(entity: Entity) -> CameraRef {
    CameraRef::from_entity_unchecked(entity)
}

/// Convert a [`RenderGraphError`] into its stable numeric code for FFI error mapping.
pub const fn render_graph_error_code(error: &RenderGraphError) -> u32 {
    error.code()
}

/// The compute dispatch of `kernel` in the shader whose registry handle bits
/// are `shader`, checked as a compute pass checks it, for C ABI callers.
pub fn compute_dispatch_from_bits(
    shader: u64,
    kernel: ComputeKernel,
    groups: [u32; 3],
) -> Result<ComputeDispatchDesc, RenderGraphError> {
    let desc = ComputeDispatchDesc::from_bits(shader, kernel, groups);
    desc.check()?;
    Ok(desc)
}

/// The registry handle bits of the compute shader `desc` dispatches.
pub const fn compute_dispatch_shader_bits(desc: &ComputeDispatchDesc) -> u64 {
    desc.shader
}

/// Begin a standalone frame-scoped [`RenderGraph`] for C ABI `execute_graph` calls.
pub fn begin_frame_script_graph(
    frame: &mut crate::driver::AcaciaRenderPipelineFrame<'_>,
) -> (RenderGraph, RenderGraphContextDesc) {
    frame.begin_script_graph()
}

/// Execute a frame-scoped [`RenderGraph`] previously started by [`begin_frame_script_graph`].
pub fn finish_frame_script_graph(
    frame: &mut crate::driver::AcaciaRenderPipelineFrame<'_>,
    graph: RenderGraph,
) -> Result<(), RenderGraphError> {
    frame.finish_script_graph(graph)
}

/// Snapshot owned metadata fields from a [`RenderGraphContext`].
pub fn render_graph_context_desc(ctx: &RenderGraphContext<'_>) -> RenderGraphContextDesc {
    ctx.to_desc()
}

/// Unpack raw bitmask bits into a [`crate::RenderingPaths`] set.
pub const fn rendering_paths_from_bits(bits: u8) -> crate::RenderingPaths {
    crate::RenderingPaths::from_bits(bits)
}

/// Pack a [`crate::RenderingPaths`] set into its raw bitmask bits.
pub const fn rendering_paths_bits(paths: crate::RenderingPaths) -> u8 {
    paths.bits()
}

/// Convert an [`acacia_gpu::GpuError`] into a script-safe [`RenderGraphError`].
pub fn render_graph_error_from_gpu(error: GpuError) -> RenderGraphError {
    RenderGraphError::GpuFailure {
        detail: error.to_string(),
    }
}

/// Access the underlying engine [`RhiRenderGraph`] of a script [`RenderGraph`].
pub fn rhi_graph(graph: &RenderGraph) -> &RhiRenderGraph {
    &graph.rhi
}

/// Mutably access the underlying engine [`RhiRenderGraph`] of a script [`RenderGraph`].
pub fn rhi_graph_mut(graph: &mut RenderGraph) -> &mut RhiRenderGraph {
    &mut graph.rhi
}

/// Access the ECS [`World`] attached to a [`RenderGraphContext`], if any.
pub fn world<'w>(ctx: &RenderGraphContext<'w>) -> Option<&'w World> {
    ctx.world
}

/// Run an engine-only RHI graph closure with both [`RhiRenderGraph`] and [`World`].
pub fn with_rhi_and_world<'w, R>(
    graph: &mut RenderGraph,
    ctx: &RenderGraphContext<'w>,
    f: impl FnOnce(&mut RhiRenderGraph, &'w World) -> R,
) -> Option<R> {
    let world = ctx.world?;
    Some(f(&mut graph.rhi, world))
}

/// Wrap an [`RhiRenderGraph`] in a script-safe [`RenderGraph`] for pass building.
pub fn wrap_rhi_graph(rhi: RhiRenderGraph, world: Option<&World>) -> RenderGraph {
    RenderGraph::from_rhi(rhi, world)
}

/// Wrap an [`RhiRenderGraph`] with explicit history textures (for tests and custom drivers).
pub fn wrap_rhi_graph_with_history(rhi: RhiRenderGraph, history_textures: Vec<(String, GpuTextureId)>) -> RenderGraph {
    RenderGraph::from_rhi_with_history(rhi, history_textures)
}

/// Recover the underlying [`RhiRenderGraph`] from a [`RenderGraph`].
pub fn unwrap_rhi_graph(graph: RenderGraph) -> RhiRenderGraph {
    graph.into_rhi()
}

/// Invoke `feature.add_passes` against an existing [`RhiRenderGraph`] and [`World`].
pub fn run_feature_passes(
    feature: &dyn crate::feature::AcaciaRenderFeature,
    graph: &mut RhiRenderGraph,
    world: &World,
) {
    let ctx = RenderGraphContext::for_output(graph, world);
    let rhi = std::mem::replace(graph, RhiRenderGraph::new(1, 1));
    let mut wrapped = RenderGraph::from_rhi(rhi, Some(world));
    feature.add_passes(&mut wrapped, &ctx);
    *graph = wrapped.into_rhi();
}

/// Invoke `feature.add_frame_passes` against an existing [`RhiRenderGraph`] and [`World`].
pub fn run_feature_frame_passes(
    feature: &dyn crate::feature::AcaciaRenderFeature,
    graph: &mut RhiRenderGraph,
    world: &World,
) {
    let ctx = RenderGraphContext::for_frame(graph, world);
    let rhi = std::mem::replace(graph, RhiRenderGraph::new(1, 1));
    let mut wrapped = RenderGraph::from_rhi(rhi, Some(world));
    feature.add_frame_passes(&mut wrapped, &ctx);
    *graph = wrapped.into_rhi();
}

/// Construct a [`RenderGraphContext`] for an output render graph.
pub fn render_graph_context_for_output<'w>(graph: &RhiRenderGraph, world: &'w World) -> RenderGraphContext<'w> {
    RenderGraphContext::for_output(graph, world)
}

/// Construct a [`RenderGraphContext`] for a frame-scoped render graph.
pub fn render_graph_context_for_frame<'w>(graph: &RhiRenderGraph, world: &'w World) -> RenderGraphContext<'w> {
    RenderGraphContext::for_frame(graph, world)
}

/// Construct a standalone [`RenderGraphContext`] (for tests and FFI bridges).
pub fn make_render_graph_context<'w>(desc: RenderGraphContextDesc, world: Option<&'w World>) -> RenderGraphContext<'w> {
    RenderGraphContext::standalone(desc, world)
}

/// Pack a [`RenderTextureHandle`] into its raw `u64` FFI representation.
pub const fn texture_handle_to_raw(handle: RenderTextureHandle) -> u64 {
    handle.to_raw()
}

/// Unpack a [`RenderTextureHandle`] from its raw `u64` FFI representation.
pub const fn texture_handle_from_raw(raw: u64) -> RenderTextureHandle {
    RenderTextureHandle::from_raw(raw)
}

/// Pack a [`RenderBufferHandle`] into its raw `u64` FFI representation.
pub const fn buffer_handle_to_raw(handle: RenderBufferHandle) -> u64 {
    handle.to_raw()
}

/// Unpack a [`RenderBufferHandle`] from its raw `u64` FFI representation.
pub const fn buffer_handle_from_raw(raw: u64) -> RenderBufferHandle {
    RenderBufferHandle::from_raw(raw)
}

/// Look up an existing named buffer in a [`RenderGraph`] for engine features.
pub fn buffer_handle(graph: &RenderGraph, name: &str) -> Option<RenderBufferHandle> {
    graph.buffer_handle(name)
}

/// Import an owned render texture into `graph` by its raw registry handle bits,
/// for the C ABI and `acacia-rendering-script`'s `RenderGraphScriptExt`.
pub fn render_graph_import_texture(
    graph: &mut RenderGraph,
    name: &str,
    texture: u64,
) -> Result<RenderTextureHandle, RenderGraphError> {
    graph.import_texture_raw(name, texture)
}

/// Import a compute buffer into `graph` by its raw handle bits, for the C ABI.
pub fn render_graph_import_buffer(
    graph: &mut RenderGraph,
    name: &str,
    buffer: u64,
) -> Result<RenderBufferHandle, RenderGraphError> {
    graph.import_buffer_raw(name, buffer)
}

/// Validate a texture handle against `graph` for immediate FFI boundary checks.
pub fn validate_texture_handle(graph: &RenderGraph, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
    graph.validate_texture_handle(handle).map(|_| ())
}

/// Validate a color texture handle against `graph` for immediate FFI boundary checks.
pub fn validate_color_texture_handle(graph: &RenderGraph, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
    graph.validate_color_texture_handle(handle).map(|_| ())
}

/// Validate a depth texture handle against `graph` for immediate FFI boundary checks.
pub fn validate_depth_texture_handle(graph: &RenderGraph, handle: RenderTextureHandle) -> Result<(), RenderGraphError> {
    graph.validate_depth_texture_handle(handle).map(|_| ())
}

/// Validate a buffer handle against `graph` for immediate FFI boundary checks.
pub fn validate_buffer_handle(graph: &RenderGraph, handle: RenderBufferHandle) -> Result<(), RenderGraphError> {
    graph.validate_buffer_handle(handle).map(|_| ())
}

/// Convert [`GraphBufferUsage`] flags into RHI [`BufferUsages`].
pub fn graph_buffer_usage_to_rhi(usage: GraphBufferUsage) -> BufferUsages {
    let mut out = BufferUsages::empty();
    if usage.contains(GraphBufferUsage::STORAGE) {
        out |= BufferUsages::STORAGE;
    }
    if usage.contains(GraphBufferUsage::UNIFORM) {
        out |= BufferUsages::UNIFORM;
    }
    if usage.contains(GraphBufferUsage::VERTEX) {
        out |= BufferUsages::VERTEX;
    }
    if usage.contains(GraphBufferUsage::INDEX) {
        out |= BufferUsages::INDEX;
    }
    if usage.contains(GraphBufferUsage::INDIRECT) {
        out |= BufferUsages::INDIRECT;
    }
    if usage.contains(GraphBufferUsage::COPY_SRC) {
        out |= BufferUsages::COPY_SRC;
    }
    if usage.contains(GraphBufferUsage::COPY_DST) {
        out |= BufferUsages::COPY_DST;
    }
    out
}

/// Convert [`PrimitiveTopology`] into RHI [`RhiPrimitiveTopology`].
pub const fn primitive_topology_to_rhi(topology: PrimitiveTopology) -> RhiPrimitiveTopology {
    match topology {
        PrimitiveTopology::PointList => RhiPrimitiveTopology::PointList,
        PrimitiveTopology::LineList => RhiPrimitiveTopology::LineList,
        PrimitiveTopology::LineStrip => RhiPrimitiveTopology::LineStrip,
        PrimitiveTopology::TriangleList => RhiPrimitiveTopology::TriangleList,
        PrimitiveTopology::TriangleStrip => RhiPrimitiveTopology::TriangleStrip,
    }
}

/// Convert a raw `u8` discriminant into [`PrimitiveTopology`].
pub const fn primitive_topology_from_u8(value: u8) -> Option<PrimitiveTopology> {
    match value {
        0 => Some(PrimitiveTopology::PointList),
        1 => Some(PrimitiveTopology::LineList),
        2 => Some(PrimitiveTopology::LineStrip),
        3 => Some(PrimitiveTopology::TriangleList),
        4 => Some(PrimitiveTopology::TriangleStrip),
        _ => None,
    }
}

/// Convert a raw `u8` discriminant into [`RenderSortCriteria`].
pub const fn render_sort_criteria_from_u8(value: u8) -> Option<RenderSortCriteria> {
    match value {
        0 => Some(RenderSortCriteria::None),
        1 => Some(RenderSortCriteria::CommonOpaque),
        2 => Some(RenderSortCriteria::CommonTransparent),
        3 => Some(RenderSortCriteria::FrontToBack),
        4 => Some(RenderSortCriteria::BackToFront),
        _ => None,
    }
}

/// Compute the pixel rectangle for `viewport` within a target of `(target_width, target_height)`.
pub fn viewport_pixel_rect(viewport: CameraViewport, target_width: u32, target_height: u32) -> CameraViewportPixels {
    let target_width = target_width.max(1);
    let target_height = target_height.max(1);
    let sanitized = viewport.sanitized();

    let left = (sanitized.x * target_width as f32)
        .floor()
        .clamp(0.0, target_width.saturating_sub(1) as f32) as u32;
    let top = (sanitized.y * target_height as f32)
        .floor()
        .clamp(0.0, target_height.saturating_sub(1) as f32) as u32;
    let right = ((sanitized.x + sanitized.width) * target_width as f32)
        .ceil()
        .clamp((left + 1) as f32, target_width as f32) as u32;
    let bottom = ((sanitized.y + sanitized.height) * target_height as f32)
        .ceil()
        .clamp((top + 1) as f32, target_height as f32) as u32;

    CameraViewportPixels {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

/// Compute the pixel aspect ratio of `viewport` within a target of `(target_width, target_height)`.
pub fn viewport_aspect(viewport: CameraViewport, target_width: u32, target_height: u32) -> f32 {
    let rect = viewport_pixel_rect(viewport, target_width, target_height);
    rect.width as f32 / rect.height.max(1) as f32
}

/// Convert an authored `rendering_path` integer into a [`RenderingPath`].
pub const fn rendering_path_from_authored(value: i64) -> Option<RenderingPath> {
    match value {
        0 => Some(RenderingPath::Deferred),
        1 => Some(RenderingPath::Forward),
        2 => Some(RenderingPath::ForwardPlus),
        _ => None,
    }
}

/// Convert a [`RenderingPath`] into its authored integer value.
pub const fn rendering_path_authored(path: RenderingPath) -> i64 {
    path as i64
}

/// Build the GPU sampler descriptor matching `sampler`.
pub fn texture_sampler_descriptor(sampler: &TextureSampler) -> acacia_rhi::SamplerDescriptor {
    sampler.descriptor_internal()
}

/// Engine-side full field bundle for constructing a [`MaterialInstance`].
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialInstanceData {
    pub surface: Option<crate::material::MaterialSurfaceState>,
    pub shader: acacia_core::AssetRef<MaterialShader>,
    pub shader_descriptor_digest: [u8; 32],
    pub value_digest: [u8; 32],
    pub uniform_words: Vec<u32>,
    pub textures: Vec<MaterialInstanceTexture>,
}

/// Construct a [`MaterialInstance`] from full engine [`MaterialInstanceData`].
pub fn material_instance_from_data(data: MaterialInstanceData) -> MaterialInstance {
    MaterialInstance {
        schema: crate::material::MATERIAL_INSTANCE_SCHEMA,
        surface: data.surface,
        shader: data.shader,
        shader_descriptor_digest: data.shader_descriptor_digest,
        value_digest: data.value_digest,
        uniform_words: data.uniform_words,
        textures: data.textures,
    }
}

/// The surface state declared on an authored surface [`MaterialInstance`], if any.
pub const fn material_instance_surface(instance: &MaterialInstance) -> Option<crate::material::MaterialSurfaceState> {
    instance.surface
}

/// The [`MaterialShader`] asset referenced by `instance`.
pub const fn material_instance_shader(instance: &MaterialInstance) -> acacia_core::AssetRef<MaterialShader> {
    instance.shader
}

/// The descriptor digest of the [`MaterialShader`] that `instance` was baked against.
pub const fn material_instance_shader_descriptor_digest(instance: &MaterialInstance) -> [u8; 32] {
    instance.shader_descriptor_digest
}

/// The value digest covering `instance`'s uniform words and texture bindings.
pub const fn material_instance_value_digest(instance: &MaterialInstance) -> [u8; 32] {
    instance.value_digest
}

/// The packed 32-bit uniform words of `instance`.
pub fn material_instance_uniform_words(instance: &MaterialInstance) -> &[u32] {
    &instance.uniform_words
}

/// The bound texture entries of `instance`.
pub fn material_instance_textures(instance: &MaterialInstance) -> &[MaterialInstanceTexture] {
    &instance.textures
}

/// Default asset id declared on `prop`, if its default value is an asset reference.
pub fn material_property_default_asset(prop: &crate::material::MaterialProperty) -> Option<AssetId> {
    match prop.default {
        acacia_value::Value::Asset(id) => Some(id),
        _ => None,
    }
}

/// Pack `instance`'s uniform buffer bytes matching `shader.uniform_size`, falling
/// back to `shader`'s declared property defaults if the word count differs, with
/// color properties converted from sRGB to linear light for the GPU buffer.
pub fn pack_material_instance_uniforms(shader: &MaterialShader, instance: &MaterialInstance) -> Vec<u8> {
    let size = shader.uniform_size as usize;
    if size == 0 {
        return Vec::new();
    }
    let word_len = size.div_ceil(4);
    let mut words = vec![0u32; word_len];
    if instance.uniform_words.len() == word_len {
        words.copy_from_slice(&instance.uniform_words);
    } else {
        for prop in &shader.properties {
            if prop.kind == crate::material::MaterialPropertyKind::Texture || !prop.offset.is_multiple_of(4) {
                continue;
            }
            let word_offset = (prop.offset / 4) as usize;
            if let Ok((packed, count)) = prop.kind.pack_uniform_words(&prop.default)
                && word_offset + count <= words.len()
            {
                words[word_offset..word_offset + count].copy_from_slice(&packed[..count]);
            }
        }
    }
    let mut bytes = bytemuck::cast_slice(&shader.linear_uniform_words(&words)).to_vec();
    bytes.truncate(size);
    bytes
}

/// Validate all fields of a [`TextRenderer`].
pub fn validate_text_renderer(renderer: &TextRenderer) -> Result<(), TextRendererError> {
    renderer.validate_internal()
}

/// The place of `error` in C# `TextRendererError`.
pub const fn text_renderer_error_code(error: TextRendererError) -> u8 {
    match error {
        TextRendererError::InvalidFontSize { .. } => 0,
        TextRendererError::InvalidPixelsPerUnit { .. } => 1,
        TextRendererError::InvalidMaxWidth { .. } => 2,
        TextRendererError::InvalidColor => 3,
    }
}

/// The place of `error` in C# `ColorVisionError`.
pub const fn color_vision_error_code(error: ColorVisionError) -> u8 {
    match error {
        ColorVisionError::InvalidStrength { .. } => 0,
    }
}

/// The place of `error` in C# `GraphicsError`.
pub const fn graphics_error_code(error: GraphicsError) -> u8 {
    match error {
        GraphicsError::InvalidRenderScale { .. } => 0,
        GraphicsError::InvalidBrightness { .. } => 1,
        GraphicsError::NilBlitSource => 2,
        GraphicsError::SameBlitTarget => 3,
        GraphicsError::StaleBlitSource => 4,
        GraphicsError::StaleBlitDestination => 5,
        GraphicsError::BlitAssetNotLoaded => 6,
        GraphicsError::UnsupportedBlitTexture => 7,
        GraphicsError::MissingResource(_) => 8,
        GraphicsError::GpuUnavailable => 9,
        GraphicsError::RenderersNotAssembled => 10,
        GraphicsError::UnknownQualityLevel { .. } => 11,
    }
}

/// Decode a raw C ABI byte ordinal into a [`acacia_text::GlyphRasterMode`].
pub const fn text_renderer_raster_mode_from_raw(raw: u8) -> Option<acacia_text::GlyphRasterMode> {
    crate::world_text::pixel_grid::raster_mode_from_raw(raw)
}

/// Validated non-text fields of a [`TextRenderer`], ready to apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValidatedTextRendererFields {
    pub font: AssetId,
    pub font_size: f32,
    pub color: Color,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub visible: bool,
    pub pixels_per_unit: f32,
    pub max_width: f32,
    pub raster_mode: acacia_text::GlyphRasterMode,
}

/// Validate [`TextRenderer`] fields before mutating or constructing a component.
#[allow(clippy::too_many_arguments)]
pub fn check_text_renderer_fields(
    font: AssetId,
    font_size: f32,
    color: Color,
    sort_layer: SortLayer,
    sort_order: SortOrder,
    visible: bool,
    pixels_per_unit: f32,
    max_width: f32,
    raster_mode: acacia_text::GlyphRasterMode,
) -> Result<ValidatedTextRendererFields, TextRendererError> {
    let candidate = TextRenderer {
        text: String::new(),
        font,
        font_size,
        color,
        sort_layer,
        sort_order,
        visible,
        pixels_per_unit,
        max_width,
        raster_mode,
    };
    candidate.validate_internal()?;
    Ok(ValidatedTextRendererFields {
        font,
        font_size,
        color,
        sort_layer,
        sort_order,
        visible,
        pixels_per_unit,
        max_width,
        raster_mode,
    })
}

/// Apply validated non-text fields to an existing [`TextRenderer`], preserving its text.
pub fn apply_text_renderer_fields(renderer: &mut TextRenderer, fields: ValidatedTextRendererFields) {
    renderer.font = fields.font;
    renderer.font_size = fields.font_size;
    renderer.color = fields.color;
    renderer.sort_layer = fields.sort_layer;
    renderer.sort_order = fields.sort_order;
    renderer.visible = fields.visible;
    renderer.pixels_per_unit = fields.pixels_per_unit;
    renderer.max_width = fields.max_width;
    renderer.raster_mode = fields.raster_mode;
}
