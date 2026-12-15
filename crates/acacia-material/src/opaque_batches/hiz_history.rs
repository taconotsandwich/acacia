//! Per-view ping-pong HiZ pyramid history and two-phase compaction sizing helpers.

use std::sync::{Mutex, PoisonError};

use acacia_ecs::World;
use acacia_gpu::api::Buffer;
use acacia_gpu::{GpuDevice, GpuDeviceId};
use acacia_render::{CurrentRenderView, CurrentViewHistory, RenderViewSpace, hiz_mip_dims};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use glam::Mat4;

use super::{OpaqueBatches, OpaqueBucket};

/// Default maximum mip levels matching `acacia_post::HiZConfig::default()`.
pub(crate) const DEFAULT_HIZ_MAX_MIPS: u32 = 10;

/// Flattened HiZ pyramid dimensions and byte size for one viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HiZPyramidLayout {
    pub width: u32,
    pub height: u32,
    pub mip_count: u32,
    pub byte_size: u64,
}

impl HiZPyramidLayout {
    pub(crate) fn new(width: u32, height: u32, max_levels: u32) -> Self {
        let mip_count = hiz_mip_level_count(width, height, max_levels);
        let byte_size = hiz_pyramid_byte_size(width, height, mip_count);
        Self {
            width,
            height,
            mip_count,
            byte_size,
        }
    }
}

/// Number of HiZ mip levels for `(width, height)`, clamped by `max_levels`.
pub(crate) fn hiz_mip_level_count(width: u32, height: u32, max_levels: u32) -> u32 {
    if width == 0 || height == 0 || max_levels == 0 {
        return 0;
    }
    let max_dim = width.max(height);
    let natural = (max_dim as f32).log2().floor() as u32 + 1;
    natural.min(max_levels)
}

/// Total byte size of a flattened f32 HiZ pyramid across `levels` mips.
pub(crate) fn hiz_pyramid_byte_size(width: u32, height: u32, levels: u32) -> u64 {
    let mut total = 0u64;
    for level in 0..levels {
        let (w, h) = hiz_mip_dims(width, height, level);
        total += u64::from(w) * u64::from(h) * 4;
    }
    total
}

/// Whether stored history matches the active GPU device and pyramid layout.
pub(crate) fn history_matches_layout(
    same_device: bool,
    stored_layout: Option<HiZPyramidLayout>,
    expected: HiZPyramidLayout,
) -> bool {
    expected.mip_count > 0 && same_device && stored_layout == Some(expected)
}

/// Whether a history ping-pong buffer must be created or resized.
pub(crate) fn should_reallocate_buffer(existing_size: Option<u64>, required_size: u64) -> bool {
    let required = required_size.max(4);
    existing_size.is_none_or(|size| size < required)
}

/// Exclusive upper bound on batch indices belonging to [`OpaqueBucket::GBuffer`].
///
/// Batches are sorted by [`OpaqueBucket`] and `GBuffer` is bucket `0`, so every
/// G-buffer batch lives in `0..gbuffer_batch_limit(batches)`.
pub(crate) fn gbuffer_batch_limit(batches: &OpaqueBatches) -> u32 {
    batches
        .runs_for(OpaqueBucket::GBuffer)
        .last()
        .map_or(0, |run| run.first_batch + run.batch_count)
}

/// Exclusive upper bound on batch indices eligible for phase-1 HiZ testing.
///
/// Two-phase Deferred only tests G-buffer batches (which `gbuffer_phase2`
/// recovers the same frame); Forward tests all opaque batches against the
/// prior frame's HiZ history.
pub(crate) fn hiz_batch_limit_for_mode(batches: &OpaqueBatches, two_phase_deferred: bool) -> u32 {
    if two_phase_deferred {
        gbuffer_batch_limit(batches)
    } else {
        batches.batches().len() as u32
    }
}

/// Word offset where phase-2 rejected item tuples begin inside `opaque_hiz_phase2_input`.
///
/// Layout: `[rejected_count, batch_compact_offsets[0..batch_count], items...]`.
pub(crate) fn phase2_items_word_offset(batch_count: u32) -> u32 {
    1 + batch_count
}

/// Total u32 words needed for `opaque_hiz_phase2_input` in worst case (every item rejected).
pub(crate) fn phase2_input_word_count(batch_count: u32, item_count: u32) -> u32 {
    phase2_items_word_offset(batch_count) + item_count * 4
}

/// Byte size of `opaque_hiz_phase2_input` (at least 4 bytes so empty bindings stay valid).
pub(crate) fn phase2_input_byte_size(batch_count: u32, item_count: u32) -> u64 {
    u64::from(phase2_input_word_count(batch_count, item_count)).max(1) * 4
}

/// Initial header words `[0, batch_compact_offsets...]` copied into `opaque_hiz_phase2_input`.
pub(crate) fn phase2_header_words(batches: &OpaqueBatches) -> Vec<u32> {
    let vis = batches.visibility_word_count() as usize;
    let items = batches.items_word_offset() as usize;
    let offsets = batches.compact_input_words().get(vis..items).unwrap_or(&[]);
    let mut header = Vec::with_capacity(1 + offsets.len());
    header.push(0u32);
    header.extend_from_slice(offsets);
    header
}

/// Active view's view-projection matrix matching the rasterized depth buffer.
pub(crate) fn active_view_projection(world: &World) -> Mat4 {
    if let Some(view) = world.get_resource::<CurrentRenderView>()
        && view.space == RenderViewSpace::World3D
    {
        return view.view_projection;
    }
    acacia_render3d::render_camera_3d_frustum(world).1
}

#[derive(Default)]
struct HiZHistoryInner {
    buffers: [Option<Buffer>; 2],
    read_slot: usize,
    device_id: Option<GpuDeviceId>,
    layout: Option<HiZPyramidLayout>,
    view_proj: Option<Mat4>,
    valid: bool,
}

/// Per-view ping-pong storage for the prior frame's HiZ max-depth pyramid.
#[derive(Default)]
pub(crate) struct HiZHistory {
    inner: Mutex<HiZHistoryInner>,
}

impl HiZHistory {
    /// Return `(prev_hiz_buffer, prev_view_proj)` if a valid pyramid exists for
    /// `device_id` and `expected` layout.
    pub(crate) fn readable(&self, device_id: GpuDeviceId, expected: HiZPyramidLayout) -> Option<(Buffer, Mat4)> {
        let guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.valid || !history_matches_layout(guard.device_id == Some(device_id), guard.layout, expected) {
            return None;
        }
        let buffer = guard.buffers[guard.read_slot].as_ref()?.clone();
        let view_proj = guard.view_proj?;
        Some((buffer, view_proj))
    }

    /// Return the non-read ping-pong buffer sized for `layout`, allocating or
    /// growing it on `gpu` as needed.
    pub(crate) fn prepare_write_buffer(&self, gpu: &GpuDevice, layout: HiZPyramidLayout) -> Option<Buffer> {
        if layout.mip_count == 0 {
            return None;
        }
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.device_id != Some(gpu.id()) {
            guard.buffers = [None, None];
            guard.valid = false;
            guard.layout = None;
            guard.view_proj = None;
            guard.device_id = Some(gpu.id());
        }
        let write_slot = 1 - guard.read_slot;
        let existing_size = guard.buffers[write_slot].as_ref().map(Buffer::size);
        if should_reallocate_buffer(existing_size, layout.byte_size) {
            let buffer = gpu
                .create_buffer(
                    &BufferDescriptor::new(
                        layout.byte_size.max(4),
                        BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
                    )
                    .with_label("hiz_history_pyramid"),
                )
                .ok()?;
            guard.buffers[write_slot] = Some(buffer);
        }
        guard.buffers[write_slot].clone()
    }

    /// Promote the just-written slot to become the readable history for the next frame.
    pub(crate) fn commit_written(&self, device_id: GpuDeviceId, layout: HiZPyramidLayout, view_proj: Mat4) {
        let mut guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        guard.read_slot = 1 - guard.read_slot;
        guard.device_id = Some(device_id);
        guard.layout = Some(layout);
        guard.view_proj = Some(view_proj);
        guard.valid = true;
    }
}

/// Resolve a valid prior-frame HiZ pyramid for the active view when history is continuous.
pub(crate) fn readable_view_hiz(world: &World, width: u32, height: u32) -> Option<(Buffer, Mat4, HiZPyramidLayout)> {
    let view_history = world.get_resource::<CurrentViewHistory>()?;
    if !view_history.is_valid() {
        return None;
    }
    let gpu = world.get_resource::<GpuDevice>()?;
    let layout = HiZPyramidLayout::new(width, height, DEFAULT_HIZ_MAX_MIPS);
    let history = view_history.state().get_or_default::<HiZHistory>();
    let (buffer, view_proj) = history.readable(gpu.id(), layout)?;
    Some((buffer, view_proj, layout))
}

/// Copy `hiz_pyramid` into the active view's ping-pong [`HiZHistory`] and commit it for next frame.
pub(crate) fn record_hiz_history_copy(
    ctx: &mut acacia_render::ComputePassContext<'_>,
    world: &World,
    res: &acacia_render::RenderResources<'_>,
    pyramid_id: acacia_render::VirtualResourceId,
    width: u32,
    height: u32,
) {
    let Some(view_history) = world.get_resource::<CurrentViewHistory>() else {
        return;
    };
    let Some(src_buf) = super::draw::graph_buffer(res, pyramid_id) else {
        return;
    };
    let layout = HiZPyramidLayout::new(width, height, DEFAULT_HIZ_MAX_MIPS);
    if layout.mip_count == 0 || src_buf.size() < layout.byte_size {
        return;
    }
    let history = view_history.state().get_or_default::<HiZHistory>();
    let Some(dst_buf) = history.prepare_write_buffer(res.gpu, layout) else {
        return;
    };
    ctx.copy_buffer(src_buf, 0, &dst_buf, 0, layout.byte_size);
    let view_proj = active_view_projection(world);
    history.commit_written(res.gpu.id(), layout, view_proj);
}
