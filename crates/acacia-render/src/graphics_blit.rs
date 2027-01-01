//! Immediate GPU texture blit and queued Rust-script blit execution over the
//! shared [`record_color_matrix`](crate::filters::record_color_matrix) pass.

use std::collections::HashSet;

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{TextureColorSpace, TextureRef};
use acacia_ecs::{Resource, World};
use acacia_gpu::api::{CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor};
use acacia_gpu::{GpuDevice, GpuTextureId, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, TextureStore};
use acacia_rhi::{
    AttachmentOps, Color, Handle, LoadOp, StoreOp, TextureFormatFeatures, TextureUsages, TextureViewDescriptor,
};
use acacia_shader::ShaderVariantCache;

use crate::context::RenderPassContext;
use crate::filters::{ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterRegion, FilterUniformSlot};
use crate::graphics::GraphicsError;
use crate::texture_resolve::{TextureResolveError, resolve_sampled};

/// One queued GPU blit from a Rust script, drained in call order by the host in
/// `Phase::PreRender` before `"ComputeDispatch"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingGraphicsBlit {
    pub source: TextureRef,
    pub destination: Handle<RuntimeRenderTextureEntry>,
}

/// Queue of GPU texture blits submitted by Rust scripts through
/// `GraphicsScriptExt::blit`, drained in call order before compute dispatches.
#[derive(Default)]
pub struct GraphicsBlitQueue {
    pending: Vec<PendingGraphicsBlit>,
    logged_failures: HashSet<(TextureRef, u8)>,
}

impl Resource for GraphicsBlitQueue {}

impl GraphicsBlitQueue {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, source: TextureRef, destination: Handle<RuntimeRenderTextureEntry>) {
        self.pending.push(PendingGraphicsBlit { source, destination });
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn drain(&mut self) -> Vec<PendingGraphicsBlit> {
        std::mem::take(&mut self.pending)
    }

    fn record_failure_once(&mut self, source: TextureRef, tag: u8) -> bool {
        const MAX_LOGGED_FAILURES: usize = 1024;
        let key = (source, tag);
        if self.logged_failures.contains(&key) {
            return false;
        }
        if self.logged_failures.len() >= MAX_LOGGED_FAILURES {
            self.logged_failures.clear();
        }
        self.logged_failures.insert(key);
        true
    }
}

/// Persistent streamed uniform slot reused across standalone graphics blits.
struct GraphicsBlitUniform(FilterUniformSlot);

impl Resource for GraphicsBlitUniform {}

/// Blit any [`TextureRef`] (`Asset`, `RenderAsset`, `Runtime`, `Render`) into
/// an owned `RuntimeRenderTexture` on the GPU using `record_color_matrix`.
///
/// The source texture's format determines how its texels are sampled and the
/// destination's format how they are written, matching render-graph blits.
/// Any temporary [`TextureStore`] texture uploaded for an imported `Asset` is
/// destroyed after the blit submission finishes recording.
pub fn blit_texture_to_runtime_render_texture(
    world: &mut World,
    source: TextureRef,
    destination: Handle<RuntimeRenderTextureEntry>,
) -> Result<(), GraphicsError> {
    if source.is_nil() {
        return Err(GraphicsError::NilBlitSource);
    }
    if matches!(texture_ref_parts(source), TextureRefParts::RuntimeRenderTexture(bits) if bits == destination.value()) {
        return Err(GraphicsError::SameBlitTarget);
    }
    {
        let targets = world
            .get_resource::<RuntimeRenderTextureRegistry>()
            .ok_or(GraphicsError::MissingResource("RuntimeRenderTextureRegistry"))?;
        if targets.get(destination).is_none() {
            return Err(GraphicsError::StaleBlitDestination);
        }
    }

    let gpu = world
        .get_resource::<GpuDevice>()
        .ok_or(GraphicsError::MissingResource("GpuDevice"))?
        .clone();
    if world.get_resource::<TextureStore>().is_none() {
        return Err(GraphicsError::MissingResource("TextureStore"));
    }
    let filters = resolve_filter_gpu(world, &gpu)?;

    let src_gpu = resolve_sampled(world, source, TextureColorSpace::Srgb).map_err(map_resolve_error)?;
    let destroy_temp = matches!(texture_ref_parts(source), TextureRefParts::Texture(_));
    let outcome = execute_blit_on_gpu(world, &gpu, &filters, src_gpu, destination);
    if destroy_temp && let Some(mut textures) = world.get_resource_mut::<TextureStore>() {
        let _ = textures.destroy(src_gpu);
    }
    outcome
}

fn resolve_filter_gpu(world: &mut World, gpu: &GpuDevice) -> Result<FilterGpu, GraphicsError> {
    if let Some(filters) = world.get_resource::<FilterGpu>()
        && filters.device_id() == gpu.id()
    {
        return Ok(filters.clone());
    }
    let built = {
        let shaders = world
            .get_resource::<ShaderVariantCache>()
            .ok_or(GraphicsError::GpuUnavailable)?;
        FilterGpu::new(gpu, &shaders).map_err(|_| GraphicsError::GpuUnavailable)?
    };
    world.insert_resource(built.clone());
    Ok(built)
}

fn execute_blit_on_gpu(
    world: &mut World,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    src_gpu: GpuTextureId,
    destination: Handle<RuntimeRenderTextureEntry>,
) -> Result<(), GraphicsError> {
    if world.get_resource::<GraphicsBlitUniform>().is_none() {
        world.insert_resource(GraphicsBlitUniform(FilterUniformSlot::new("acacia_graphics_blit")));
    }
    let slot = world.resource::<GraphicsBlitUniform>().0.clone();

    world
        .resource_scope::<TextureStore, _>(|world, mut textures| {
            let target = {
                let mut runtime_render_textures = world
                    .get_resource_mut::<RuntimeRenderTextureRegistry>()
                    .ok_or(GraphicsError::MissingResource("RuntimeRenderTextureRegistry"))?;
                runtime_render_textures
                    .ensure_gpu_target(destination, gpu, &mut textures)
                    .ok_or(GraphicsError::StaleBlitDestination)?
            };
            if src_gpu == target.color_texture {
                return Err(GraphicsError::SameBlitTarget);
            }
            if textures
                .sample_count(src_gpu)
                .map_err(|_| GraphicsError::GpuUnavailable)?
                != 1
            {
                return Err(GraphicsError::UnsupportedBlitTexture);
            }
            let src_format = textures.format(src_gpu).map_err(|_| GraphicsError::GpuUnavailable)?;
            let src_ok = gpu.texture_format_capabilities(src_format).is_some_and(|caps| {
                caps.allowed_usages.contains(TextureUsages::TEXTURE_BINDING)
                    && caps.features.contains(TextureFormatFeatures::FILTERABLE)
            });
            let dst_ok = gpu
                .texture_format_capabilities(target.format)
                .is_some_and(|caps| caps.allowed_usages.contains(TextureUsages::RENDER_ATTACHMENT));
            if !src_ok || !dst_ok {
                return Err(GraphicsError::UnsupportedBlitTexture);
            }

            let source_view = textures.view(src_gpu).map_err(|_| GraphicsError::GpuUnavailable)?;
            let dest_texture = textures
                .texture(target.color_texture)
                .map_err(|_| GraphicsError::GpuUnavailable)?;
            let dest_view = dest_texture.create_view(&TextureViewDescriptor {
                mip_level_count: Some(1),
                ..Default::default()
            });

            let spec = ColorMatrixSpec {
                rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
                alpha_scale: 1.0,
                saturation: 1.0,
                alpha_mode: ColorMatrixAlphaMode::HdrStraight,
                region: FilterRegion::full(),
            };

            let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("acacia_graphics_blit"),
            });
            {
                let pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("acacia_graphics_blit"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &dest_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: AttachmentOps {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let mut ctx = RenderPassContext::new(pass);
                crate::filters::record_color_matrix(
                    &mut ctx,
                    gpu,
                    filters,
                    &slot,
                    target.format,
                    target.sample_count,
                    source_view,
                    None,
                    &spec,
                )
                .map_err(|_| GraphicsError::GpuUnavailable)?;
            }
            let cmd = encoder.finish();
            gpu.submit(cmd).map_err(|_| GraphicsError::GpuUnavailable)?;
            if let Some(mut runtime_render_textures) = world.get_resource_mut::<RuntimeRenderTextureRegistry>() {
                runtime_render_textures.mark_written(destination);
            }
            Ok(())
        })
        .unwrap_or(Err(GraphicsError::MissingResource("TextureStore")))
}

fn map_resolve_error(error: TextureResolveError) -> GraphicsError {
    match error {
        TextureResolveError::Nil => GraphicsError::NilBlitSource,
        TextureResolveError::StaleHandle(_) => GraphicsError::StaleBlitSource,
        TextureResolveError::UnknownAsset(_)
        | TextureResolveError::WrongAssetType { .. }
        | TextureResolveError::AssetNotLoaded { .. }
        | TextureResolveError::InvalidRenderTextureAsset(_) => GraphicsError::BlitAssetNotLoaded,
        TextureResolveError::UnsampleableImage(_)
        | TextureResolveError::UnsupportedPixelFormat(_)
        | TextureResolveError::DimensionsOutOfRange { .. }
        | TextureResolveError::IncompletePixelData(_)
        | TextureResolveError::NoCpuPixels(_) => GraphicsError::UnsupportedBlitTexture,
        TextureResolveError::MissingResource(name) => GraphicsError::MissingResource(name),
        TextureResolveError::GpuTextureCreation(_) => GraphicsError::GpuUnavailable,
    }
}

fn failure_tag(error: GraphicsError) -> u8 {
    match error {
        GraphicsError::InvalidRenderScale { .. } => 1,
        GraphicsError::InvalidBrightness { .. } => 2,
        GraphicsError::NilBlitSource => 3,
        GraphicsError::SameBlitTarget => 4,
        GraphicsError::StaleBlitSource => 5,
        GraphicsError::StaleBlitDestination => 6,
        GraphicsError::BlitAssetNotLoaded => 7,
        GraphicsError::UnsupportedBlitTexture => 8,
        GraphicsError::MissingResource(_) => 9,
        GraphicsError::GpuUnavailable => 10,
        GraphicsError::RenderersNotAssembled => 11,
        GraphicsError::UnknownQualityLevel { .. } => 12,
    }
}

/// Drain and execute every Rust-script queued blit in call order before
/// `"ComputeDispatch"` runs in `Phase::PreRender`.
///
/// An idle frame checks the queue read-only and returns without marking any
/// resource changed. Any queued blit that fails logs once per `(source, reason)`
/// and never panics.
pub fn execute_graphics_blits_system(world: &mut World) {
    let has_pending = world
        .get_resource::<GraphicsBlitQueue>()
        .is_some_and(|queue| !queue.is_empty());
    if !has_pending {
        return;
    }
    let pending = world
        .get_resource_mut::<GraphicsBlitQueue>()
        .map(|mut queue| queue.drain())
        .unwrap_or_default();
    for blit in pending {
        if let Err(error) = blit_texture_to_runtime_render_texture(world, blit.source, blit.destination) {
            let should_log = world
                .get_resource_mut::<GraphicsBlitQueue>()
                .is_none_or(|mut queue| queue.record_failure_once(blit.source, failure_tag(error)));
            if should_log {
                tracing::warn!("queued graphics blit from {:?} failed: {error}", blit.source);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/graphics_blit/mod.rs"]
mod tests;
